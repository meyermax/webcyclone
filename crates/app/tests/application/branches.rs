//! GIT-4, ED-5 (step 7 of stage 3, item 6, docs/decisions/0057): a checkout that changes the file of an open
//! document on the disk does not lose the edits of the user that are not saved: the document keeps them and
//! says that the file changed on the disk (Keep Changes, Reload from Disk); a document without edits shows the
//! text of the new branch. With the built-in plugin `git` and the system `git` of the test.

use std::{path::Path, process::Command, sync::OnceLock, time::Duration};

use gpui_kit::TestAppContext;
use webcyclone_app::Startup;
use webcyclone_core::{
    Registry, TrustLevel,
    api::{Host, commands::Argument, errors::ApiError},
};

use crate::support::{FILE, OTHER_FILE, Profile, Running};

/// The configuration of the `git` of the test, for the runs of the plugin too.
static ENVIRONMENT: OnceLock<Vec<(String, String)>> = OnceLock::new();

fn with_git(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let (plugin, git) = webcyclone_builtin_git::with_handle(host.clone());
    git.queue()
        .set_environment(ENVIRONMENT.get().cloned().unwrap_or_default());
    registry
        .register(plugin, TrustLevel::BuiltIn)
        .err()
        .into_iter()
        .collect()
}

fn git(root: &Path, arguments: &[&str]) {
    let mut command = Command::new("git");
    command.args(arguments).current_dir(root).env("LC_ALL", "C");
    for (name, value) in ENVIRONMENT.get().unwrap() {
        command.env(name, value);
    }
    let output = command.output().expect("git is installed");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

impl Running {
    /// Waits for the plugin to do what it was asked: its processes and threads are real.
    fn wait_for_git(&self, what: &str, done: impl Fn(&Running) -> bool) {
        for _ in 0..2000 {
            self.settle();
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not happen");
    }

    fn document_named(&self, name: &str) -> (String, bool, bool) {
        let documents = self.documents().into_iter();
        let mut found = documents.filter(|document| document.0 == name);
        let (_, text, modified, conflict) = found.next().expect("open");
        (text, modified, conflict)
    }
}

#[gpui_kit::test]
fn git4_a_checkout_keeps_the_edits_of_an_open_document_that_are_not_saved(cx: &mut TestAppContext) {
    // The processes of git and the threads of the plugin wake the tasks of the test.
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
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first"]);
    git(&root, &["switch", "-q", "-c", "other"]);
    std::fs::write(root.join(FILE), "let other;\n").unwrap();
    std::fs::write(root.join(OTHER_FILE), "let changed;\n").unwrap();
    git(&root, &["commit", "-q", "-a", "-m", "other"]);
    git(&root, &["switch", "-q", "main"]);

    let startup = Startup {
        register_plugins: with_git,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.app.trust.set(true);
    running.wait_for_git("the branch is shown", |running| {
        let items = running.app.services.status_items.items("en");
        items
            .iter()
            .any(|item| item.id == "git.branch" && item.text == "main")
    });
    running.open_file(OTHER_FILE);
    running.open_file(FILE);
    running.type_text("// mine\n");
    assert!(running.document_named(FILE).1, "an edit that is not saved");

    running.execute(
        "git.checkout",
        vec![Argument::new("branch", "refs/heads/other")],
    );
    running.wait_for_git("the branch is checked out", |running| {
        let items = running.app.services.status_items.items("en");
        items
            .iter()
            .any(|item| item.id == "git.branch" && item.text == "other")
    });
    // What the watcher of the disk tells the editor in the application.
    for file in [FILE, OTHER_FILE] {
        running.app.watcher.saw(&root.join(file), false);
    }
    running.wait_for_git("the editor read the disk", |running| {
        running.document_named(OTHER_FILE).0 == "let changed;\n" && running.document_named(FILE).2
    });
    let (text, modified, conflict) = running.document_named(FILE);
    assert_eq!(text, "// mine\nlet a;\n", "the edit is kept");
    assert!(
        modified && conflict,
        "and the document says that the disk changed"
    );
    assert_eq!(
        std::fs::read_to_string(root.join(FILE)).unwrap(),
        "let other;\n",
        "the disk has the branch"
    );
    let (_, modified, conflict) = running.document_named(OTHER_FILE);
    assert!(
        !modified && !conflict,
        "a document without edits shows the new text"
    );
}
