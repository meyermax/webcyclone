//! SEC-2: the user trusts the project with a command that asks first, the mark is kept outside of the
//! project and survives a restart; REL-1: the programs of plugins end with the application.

use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use webcyclone_app::{TRUST_PROJECT, register_builtin_plugins};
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
        assert!(
            running.cx.borrow().has_pending_prompt(),
            "the command asks first"
        );
        running.cx.borrow().simulate_prompt_answer("Cancel");
        running.settle();
        assert!(!running.app.trust.is_trusted());
        assert!(!file.exists(), "nothing is remembered");

        running.execute(TRUST_PROJECT, Vec::new());
        running.cx.borrow().simulate_prompt_answer("Trust Project");
        running.settle();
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
        assert!(!running.cx.borrow().has_pending_prompt());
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
