//! Question 1: which `git` runs. The stub `/usr/bin/git` of macOS is never run; a `git` that is not there, too old,
//! not git, or hangs, is a refusal with advice (AG-6) and never a window of the system.

use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_stage5_config_repo::{
    Git, Layout, codes,
    git::{APPLE_STUB, Disk, RealDisk, Run, XCODE_SELECT_LINK, candidates, developer_git},
};

/// A disk of files and links named in the test.
#[derive(Default)]
struct FakeDisk {
    files: Vec<PathBuf>,
    links: BTreeMap<PathBuf, PathBuf>,
}

impl Disk for FakeDisk {
    fn is_file(&self, path: &Path) -> bool {
        self.files.iter().any(|file| file == path)
    }
    fn read_link(&self, path: &Path) -> Option<PathBuf> {
        self.links.get(path).cloned()
    }
}

fn disk(files: &[&str]) -> FakeDisk {
    FakeDisk {
        files: files.iter().map(PathBuf::from).collect(),
        links: BTreeMap::new(),
    }
}

const CLT_GIT: &str = "/Library/Developer/CommandLineTools/usr/bin/git";

/// GIT-5, AG-6: on macOS Homebrew comes first, then the git of the developer tools found on the disk, then
/// `PATH`; the stub `/usr/bin/git` is never a candidate.
#[test]
fn git5_on_macos_the_stub_of_apple_is_never_run() {
    let path = std::ffi::OsString::from("/usr/bin:/bin:/usr/local/bin:/opt/local/bin");
    let all = disk(&[
        "/opt/homebrew/bin/git",
        CLT_GIT,
        APPLE_STUB,
        "/opt/local/bin/git",
    ]);
    assert_eq!(
        candidates(None, Some(&path), true, &all),
        ["/opt/homebrew/bin/git", CLT_GIT, "/opt/local/bin/git"].map(PathBuf::from)
    );
    // No Homebrew, no developer tools: the stub is the only git in PATH, and it is not tried.
    let stub_only = disk(&[APPLE_STUB]);
    assert!(candidates(None, Some(&path), true, &stub_only).is_empty());
    // The setting names the stub, or a name that PATH resolves to it: the git it would run, when there is one.
    assert_eq!(
        candidates(Some(APPLE_STUB), Some(&path), true, &all),
        [PathBuf::from(CLT_GIT)]
    );
    assert_eq!(
        candidates(
            Some("git"),
            Some(&path),
            true,
            &disk(&[APPLE_STUB, CLT_GIT])
        ),
        [PathBuf::from(CLT_GIT)]
    );
    assert!(candidates(Some("git"), Some(&path), true, &stub_only).is_empty());
    // On Linux `/usr/bin/git` is git.
    assert_eq!(
        candidates(None, Some(&path), false, &stub_only),
        [PathBuf::from(APPLE_STUB)]
    );
}

/// GIT-5: the active developer directory is the link `xcode-select -s` writes; Xcode as well as the command line
/// tools.
#[test]
fn git5_the_developer_directory_is_read_from_the_disk() {
    let mut xcode = disk(&[
        "/Applications/Xcode-beta.app/Contents/Developer/usr/bin/git",
        CLT_GIT,
    ]);
    xcode.links.insert(
        PathBuf::from(XCODE_SELECT_LINK),
        PathBuf::from("/Applications/Xcode-beta.app/Contents/Developer"),
    );
    assert_eq!(
        developer_git(&xcode),
        Some(PathBuf::from(
            "/Applications/Xcode-beta.app/Contents/Developer/usr/bin/git"
        ))
    );
    assert_eq!(
        developer_git(&disk(&[CLT_GIT])),
        Some(PathBuf::from(CLT_GIT))
    );
    assert_eq!(developer_git(&disk(&[])), None);
    if cfg!(target_os = "macos") {
        // This machine: the tools are there.
        let found = developer_git(&RealDisk).expect("the developer tools of this machine");
        let git = Git::at(&found).unwrap();
        assert!(
            git.version >= webcyclone_stage5_config_repo::git::MINIMUM,
            "{:?}",
            git.version
        );
    }
}

fn script(dir: &Path, name: &str, text: &str) -> PathBuf {
    let file = dir.join(name);
    fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    file
}

/// AG-6: a git that is not there, not git, or too old is a refusal that says what to do.
#[test]
fn ag6_no_git_is_a_refusal_with_advice() {
    let dir = tempfile::tempdir().unwrap();
    let missing = Git::at(&dir.path().join("git")).unwrap_err();
    assert_eq!(missing.code, codes::NO_GIT);
    assert!(missing.message.contains("does not start"), "{missing}");
    let hub = Git::at(&script(dir.path(), "hub", "echo 'hub version 2.14.2'")).unwrap_err();
    assert!(hub.message.contains("is not git"), "{hub}");
    let old = Git::at(&script(
        dir.path(),
        "old",
        "echo 'git version 2.39.5 (Apple Git-154)'",
    ))
    .unwrap_err();
    assert!(old.message.contains("2.39.5 is too old"), "{old}");
    assert!(old.expected.contains("2.41.0"), "{old}");
    let none = Git::find(Some(&dir.path().join("nothing").to_string_lossy()), None).unwrap_err();
    assert_eq!(none.code, codes::NO_GIT);
    assert!(
        none.fix.contains("git.path") && none.fix.contains("reading"),
        "{none}"
    );
}

/// REL-1, AR-4: a git that hangs is ended at its limit.
#[test]
fn rel1_a_git_that_hangs_is_ended_at_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let hanging = script(
        dir.path(),
        "git",
        "if [ \"$1\" = --version ]; then echo 'git version 2.50.1'; exit 0; fi\nexec sleep 30",
    );
    let git = Git::at(&hanging)
        .unwrap()
        .with_timeout(Duration::from_millis(300));
    let layout = Layout::separate(dir.path(), dir.path());
    let started = Instant::now();
    let refusal = git.run(&layout, Run::read(["status"])).unwrap_err();
    assert_eq!(refusal.code, codes::GIT_TIMEOUT, "{refusal}");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}
