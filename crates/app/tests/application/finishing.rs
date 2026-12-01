//! Before a project closes, the application waits for what the plugin `git` writes and says what it waits for
//! (review A, findings 3, 4 and 13; `docs/decisions/0062-review-a-fixes.md`): a checkout that a smudge filter makes
//! slow, as LFS does, is not cut in the middle by Close Project; the project closes when it ends, with every
//! file and no lock.

use std::{
    path::Path,
    process::Command,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::Duration,
};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{FINISHING_ID, RegisteredViews, Startup, register_views};
use webcyclone_builtin_git::Git;
use webcyclone_core::{Registry, api::Host};

use crate::support::{FILE, Profile};

static ENVIRONMENT: OnceLock<Vec<(String, String)>> = OnceLock::new();
static GIT: OnceLock<Arc<Git>> = OnceLock::new();

fn git_of_the_test(
    host: Host,
) -> (
    webcyclone_core::api::Plugin,
    webcyclone_view_api::NativeViews,
) {
    let (plugin, git, views) = webcyclone_builtin_git::with_views(host);
    git.queue()
        .set_environment(ENVIRONMENT.get().cloned().unwrap_or_default());
    let _ = GIT.set(git);
    (plugin, views)
}

fn with_git_views(registry: &Registry, host: &Host) -> RegisteredViews {
    register_views(registry, host, [("git", git_of_the_test as _)])
}

fn git(root: &Path, arguments: &[&str]) -> String {
    let mut command = Command::new("git");
    command
        .args(arguments)
        .current_dir(root)
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE");
    for (name, value) in ENVIRONMENT.get().unwrap() {
        command.env(name, value);
    }
    let output = command.output().expect("git is installed");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// REL-1, UI-8 (finding 4): Close Project while a process of the plugin `git` that it asked to let finish runs —
/// as its checkout does (`git4_a_checkout_is_waited_for_before_the_project_closes` of the plugin) — waits for it
/// with a dialog that says what it waits for in the words of the plugin; the project closes when the process
/// ends.
#[gpui_kit::test]
fn rel1_ui8_close_project_waits_for_a_write_and_says_so(cx: &mut TestAppContext) {
    use webcyclone_core::api::{
        commands::Commands as _,
        processes::{ProcessCommand, Processes as _},
        texts::Message,
    };
    // The process wakes the tasks of the test.
    cx.executor().allow_parking();
    let profile = Profile::new();
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("gitconfig");
    std::fs::write(
        &config,
        "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n",
    )
    .unwrap();
    let home_path = home.path().to_str().unwrap().to_owned();
    let _ = ENVIRONMENT.set(vec![
        ("HOME".into(), home_path.clone()),
        ("XDG_CONFIG_HOME".into(), home_path),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("GIT_CONFIG_GLOBAL".into(), config.to_str().unwrap().into()),
    ]);
    let root = profile.project().to_owned();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    std::fs::write(root.join(FILE), "let a;\n").unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let startup = Startup {
        register_plugins_with_views: with_git_views,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.app.trust.set(true);
    running.settle();
    // A write of the plugin that takes a second, as its queue marks one (`run.rs`).
    let ended = home.path().join("ended");
    let command = ProcessCommand::new(
        "/bin/sh",
        [
            "-c".to_owned(),
            format!("sleep 1; touch '{}'", ended.display()),
        ],
    );
    let processes = running.app.processes.clone();
    let number =
        webcyclone_core::testing::wait(processes.start("git.git".into(), command)).unwrap();
    processes
        .finish_before_leaving(
            number,
            Message::new("progress.checkout").with("branch", "topic"),
        )
        .unwrap();

    running
        .app
        .runner
        .execute("app.close-project".into(), Vec::new())
        .unwrap();
    running.cx.borrow().run_until_parked();
    assert!(
        running.window_is_open(),
        "the project closed at once: it did not wait for the write that runs"
    );
    let shown = running
        .update(|window, _| {
            let text = window.try_find(FINISHING_ID)?;
            Some(text.label().unwrap_or_default().to_owned())
        })
        .expect("the dialog says what it waits for");
    assert!(shown.contains("Checking out topic…"), "{shown}");
    assert!(!ended.exists(), "the write still runs");
    assert!(running.window_is_open(), "the project waits for it");

    for _ in 0..4000 {
        running.settle();
        if !running.window_is_open() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !running.window_is_open(),
        "the project closes when the write ends"
    );
    assert!(ended.exists(), "it was not cut in the middle");
    let _ = Rc::clone(&profile);
}

/// The task of a plugin that changes the files until its channel says it is over, as the operations of the
/// plugin `git` do for a commit of several processes.
static WRITING: OnceLock<(async_channel::Sender<()>, async_channel::Receiver<()>)> =
    OnceLock::new();

fn with_a_writer(registry: &Registry, host: &Host) -> Vec<webcyclone_core::api::errors::ApiError> {
    use webcyclone_core::{
        TrustLevel,
        api::manifest::StringResource,
        testing::{background_task, handlers, plugin},
    };
    let mut writer = plugin("writer", vec![background_task("writer.work", false).into()]);
    writer.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"Writer\"\nwriting = \"Writing the files of the project…\"".into(),
    }];
    writer.handlers = handlers(|_| async {
        let (_, over) = WRITING.get_or_init(async_channel::unbounded);
        let _ = over.recv().await;
        Ok(())
    });
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    errors.extend(registry.register(writer, TrustLevel::BuiltIn).err());
    errors
}

/// REL-1, UI-8 (finding 1 of the review C, docs/decisions/0064): a task of a plugin that says it changes the files
/// (`background.finish-before-leaving`) — a work of several processes and of the reads between them, such as a
/// commit of the window Commit that sets the index after `git commit` — is waited for before the project closes,
/// with its text in the dialog, until it takes it back, not only while one of its processes runs.
#[gpui_kit::test]
fn rel1_ui8_close_project_waits_for_a_task_that_changes_the_files(cx: &mut TestAppContext) {
    use webcyclone_core::api::{
        background::Background as _, commands::Commands as _, texts::Message,
    };
    let profile = Profile::new();
    let startup = Startup {
        register_plugins: with_a_writer,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let background = running.app.services.background.clone();
    background.start("writer.work".into()).unwrap();
    running.settle();
    background
        .finish_before_leaving("writer.work".into(), Some(Message::new("writing")))
        .unwrap();
    running
        .app
        .runner
        .execute("app.close-project".into(), Vec::new())
        .unwrap();
    running.settle();
    assert!(
        running.window_is_open(),
        "the project closed at once: it did not wait for the task that changes the files"
    );
    let shown = running
        .update(|window, _| {
            let text = window.try_find(FINISHING_ID)?;
            Some(text.label().unwrap_or_default().to_owned())
        })
        .expect("the dialog says what it waits for");
    assert!(
        shown.contains("Writing the files of the project…"),
        "{shown}"
    );
    // Between two of its processes nothing of it runs: still waited for.
    running
        .cx
        .borrow()
        .executor()
        .advance_clock(Duration::from_secs(5));
    running.settle();
    assert!(running.window_is_open(), "the project waits for the task");
    background
        .finish_before_leaving("writer.work".into(), None)
        .unwrap();
    running.settle();
    assert!(
        !running.window_is_open(),
        "the project closes when the task says its work is over"
    );
    let (writing, _) = WRITING.get().unwrap();
    let _ = writing.try_send(());
    let _ = Rc::clone(&profile);
}
