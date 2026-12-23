//! The statuses of the files for the core (GIT-1): the seven states, an ignored directory as one entry, a
//! rename, a conflict; read again when the files, the index or HEAD change; a stale status is stopped and
//! never told.

use std::sync::atomic::Ordering;

use webcyclone_core::{
    api::project::{ChangeKind, FileChange, ProjectEvent},
    testing::eventually,
};

use super::support::{Fixture, Start, described, start, write};

/// GIT-1: every state of `vcs.file-state`, from the index and from the disk.
#[test]
fn git1_the_statuses_have_the_seven_states() {
    let fixture = Fixture::new();
    let root = fixture.repository("states");
    for name in ["gone.txt", "old-name.txt", "both.txt"] {
        write(&root.join(name), &format!("{name}\n"));
    }
    write(&root.join(".gitignore"), "node_modules/\n*.log\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "files"]);
    // A conflict in `both.txt`.
    fixture.git(&root, &["switch", "-q", "-c", "other"]);
    write(&root.join("both.txt"), "theirs\n");
    fixture.git(&root, &["commit", "-q", "-am", "theirs"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("both.txt"), "ours\n");
    fixture.git(&root, &["commit", "-q", "-am", "ours"]);
    assert!(
        !fixture
            .git_output(&root, &["merge", "other"])
            .status
            .success()
    );
    // The rest.
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    fixture.git(&root, &["mv", "old-name.txt", "new-name.txt"]);
    write(&root.join("src/new.ts"), "export {};\n");
    fixture.git(&root, &["add", "src/new.ts"]);
    write(&root.join("notes/Отчёт.md"), "# отчёт\n");
    write(
        &root.join("node_modules/left-pad/index.js"),
        "module.exports = 1;\n",
    );
    write(&root.join("debug.log"), "log\n");

    let running = start(&root, Start::default());
    running.settled();
    running.statuses_become(&[
        "a.txt modified",
        "both.txt conflicted",
        "debug.log ignored",
        "gone.txt deleted",
        "new-name.txt renamed",
        "node_modules ignored",
        "notes untracked",
        "src/new.ts added",
    ]);
}

/// GIT-1: the statuses follow the disk and the index: a change of a file, `git add`, a commit.
#[test]
fn git1_the_statuses_follow_the_files_the_index_and_head() {
    let fixture = Fixture::new();
    let root = fixture.repository("follow");
    let running = start(&root, Start::default());
    running.settled();
    running.statuses_become(&[]);
    write(&root.join("a.txt"), "changed\n");
    running.statuses_become(&["a.txt modified"]);
    write(&root.join("b.txt"), "new\n");
    running.statuses_become(&["a.txt modified", "b.txt untracked"]);
    fixture.git(&root, &["add", "b.txt"]);
    running.statuses_become(&["a.txt modified", "b.txt added"]);
    fixture.git(&root, &["commit", "-q", "-am", "both"]);
    running.statuses_become(&[]);
}

/// GIT-1, AR-4: changes that keep coming stop the status that runs for a newer one, up to three in a row; a
/// stopped status is never told, though `gix` gives what it had by then without an error.
#[test]
fn git1_a_stale_status_is_stopped_and_never_told() {
    let fixture = Fixture::new();
    let root = fixture.repository("stale");
    let files = 3_000;
    for number in 0..files {
        write(&root.join(format!("d{}/f{number}.txt", number % 30)), "x\n");
    }
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "many"]);
    for number in 0..files {
        write(&root.join(format!("d{}/f{number}.txt", number % 30)), "y\n");
    }
    let running = start(
        &root,
        Start {
            watch_the_disk: false,
            ..Start::default()
        },
    );
    let change = || {
        let change = FileChange {
            path: "d0/f0.txt".into(),
            kind: ChangeKind::Changed,
        };
        running
            .host
            .calls
            .project_event(ProjectEvent::FilesChanged(vec![change]));
    };
    // Until one is stopped: the first status may not have begun when the first changes come.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while running.git.statuses_stopped() == 0 && std::time::Instant::now() < deadline {
        change();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    running.settled();
    let told = running.vcs.statuses.lock().unwrap().clone();
    assert!(!told.is_empty());
    for statuses in &told {
        assert_eq!(statuses.len(), files, "a status that was told is whole");
        assert!(
            described(statuses)
                .iter()
                .all(|status| status.ends_with(" modified"))
        );
    }
    assert!(
        running.git.statuses_stopped() > 0,
        "a newer status stopped one: {} told",
        told.len()
    );
    let errors = running.host.registry.stats("git").unwrap();
    assert_eq!(errors.errors, 0, "{:?}", errors.last_error);
}

/// GIT-1: a core without the service of the statuses yet (`host.not-connected`, step 4) is no error of the
/// plugin.
#[test]
fn git1_a_core_without_the_statuses_is_no_error() {
    let fixture = Fixture::new();
    let root = fixture.repository("without");
    write(&root.join("a.txt"), "changed\n");
    let running = start(
        &root,
        Start {
            connected: false,
            ..Start::default()
        },
    );
    eventually(|| running.git.snapshot().is_some() && running.git.is_idle());
    let stats = running.host.registry.stats("git").unwrap();
    assert_eq!(stats.errors, 0, "{:?}", stats.last_error);
    assert_eq!(running.vcs.bases_changed.load(Ordering::SeqCst), 0);
    assert!(running.vcs.statuses.lock().unwrap().is_empty());
}

/// AR-4, GIT-1, found on the machine of the owner (docs/decisions/0066): a program of data protection wrote
/// its extended attribute on a file each time the status read it; the system told that the file changed, and
/// the plugin read the status again — 18 times a second for as long as the project was open. An attribute is
/// no change of a file (`webcyclone_core`, `seen`): the round ends at once.
#[cfg(target_os = "macos")]
#[test]
fn ar4_git1_an_attribute_written_when_the_status_reads_a_file_starts_no_round_of_statuses() {
    use std::time::{Duration, Instant};

    let fixture = Fixture::new();
    let root = fixture.repository("attribute");
    write(&root.join("empty.ts"), "");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "an empty file"]);
    let running = start(&root, Start::default());
    running.settled();

    let attribute = |value: usize| {
        let written = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "dev.webcyclone.test", &value.to_string()])
            .arg(root.join("empty.ts"))
            .status()
            .unwrap();
        assert!(written.success());
    };
    let read = || running.vcs.statuses.lock().unwrap().len();
    let began = read();
    // The program of protection: an attribute after every status the core is told, as after every read.
    attribute(0);
    let mut answered = began;
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        let now = read();
        if now != answered {
            answered = now;
            attribute(now);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let rounds = read() - began;
    assert!(rounds <= 2, "{rounds} statuses after one attribute");
    // What changed is still told.
    write(&root.join("empty.ts"), "export {};\n");
    running.statuses_become(&["empty.ts modified"]);
}
