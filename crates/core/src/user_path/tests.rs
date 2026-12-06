//! The `PATH` of the shell of the user (docs/decisions/0090), on the real `zsh` of the system in a home of the test:
//! the files of the shell of the person who runs the tests are never read.

#![cfg(unix)]

use std::time::Instant;

use super::*;

/// A home of the test with these files of the shell.
fn home(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "webcyclone-user-path-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    dir
}

/// `zsh` with `home` as its home and the directory of its files.
fn in_home(home: &Path, limit: Duration) -> UserPath {
    let home_text = home.display().to_string();
    let changes = vec![
        ("HOME".to_owned(), Some(home_text.clone())),
        ("ZDOTDIR".to_owned(), Some(home_text)),
    ];
    UserPath::of_shell("/bin/zsh", changes, home, limit)
}

/// PL-12 (docs/decisions/0090): the `PATH` is the one the files of the shell make — what they print around it does not
/// count —, and it is read once, however many ask for it at once and later.
#[test]
fn pl12_the_path_is_the_one_the_files_of_the_shell_make_read_once() {
    let files = [(
        ".zshrc",
        "export PATH=\"$HOME/tools:$PATH\"\nprint read >> \"$HOME/reads\"\necho 'hello from .zshrc'\n",
    )];
    let home = home("files", &files);
    let path = in_home(&home, READ_LIMIT);
    let asking: Vec<_> = (0..3)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || path.get_blocking())
        })
        .collect();
    let found: Vec<_> = asking
        .into_iter()
        .map(|asked| asked.join().unwrap())
        .collect();
    let again = path.get_blocking();
    for other in found.iter().chain([&again]) {
        assert_eq!(other, &found[0]);
    }
    let found = &found[0];
    let tools = format!("{}/tools:", home.display());
    assert!(found.path.starts_with(&tools), "{found:?}");
    assert_eq!(found.source, "the PATH of /bin/zsh");
    assert_eq!(found.why_not_the_shell, None);
    let reads = std::fs::read_to_string(home.join("reads")).unwrap();
    assert_eq!(reads, "read\n", "the files of the shell are read once");
}

/// REL-1, AG-6 (docs/decisions/0090): a shell that ends before it says its `PATH`, says something that is not one, or
/// does not answer in time leaves the `PATH` of the application, with the reason; the one that does not answer is
/// ended with what it started.
#[test]
fn rel1_a_shell_that_does_not_say_its_path_leaves_the_one_of_the_application() {
    let application = std::env::var("PATH").unwrap();
    let cases = [
        ("exits", "exit 3\n", "said no PATH"),
        ("empty", "PATH=\n", "said something that is not a PATH"),
        (
            "relative",
            "PATH=bin:.\n",
            "said something that is not a PATH",
        ),
        (
            "slow",
            "/bin/sleep 30 &\nprint $! > \"$HOME/sleep\"\nwait\n",
            "did not say its PATH within 500 ms",
        ),
    ];
    for (name, zshrc, why) in cases {
        let home = home(name, &[(".zshrc", zshrc)]);
        let began = Instant::now();
        let found = in_home(&home, Duration::from_millis(500)).get_blocking();
        assert_eq!(found.path, application, "{name}");
        assert_eq!(found.source, "the PATH of the application", "{name}");
        assert_eq!(
            found.why_not_the_shell,
            Some(format!("/bin/zsh {why}")),
            "{name}"
        );
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "{name}: {:?}",
            began.elapsed()
        );
        if name == "slow" {
            let sleep: i32 = std::fs::read_to_string(home.join("sleep"))
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            let sleep = rustix::process::Pid::from_raw(sleep).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while rustix::process::test_kill_process(sleep).is_ok() {
                assert!(
                    Instant::now() < deadline,
                    "what the shell started outlives the read"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// PL-12 (docs/decisions/0090): a build for the tests never reads the files of the shell of the user who runs them.
#[test]
fn pl12_a_build_for_the_tests_reads_no_file_of_the_shell_of_the_user() {
    let found = UserPath::of_the_user().get_blocking();
    assert_eq!(found.path, std::env::var("PATH").unwrap());
    assert_eq!(
        found.why_not_the_shell.as_deref(),
        Some("a build for the tests reads no file of the shell of the user")
    );
}
