//! Tests of `scripts/fetch-fixtures.sh` (stage 0, step 2).
//!
//! The script is fed a local fake archive through a `file://` URL, so the
//! tests never touch the network.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/fetch-fixtures.sh");
const CHECKER: &str = "const a = 1;\r\nconst b = 2;\r\nexport { a, b };\r\n";

/// A fake `microsoft/TypeScript` archive laid out like the GitHub one: a
/// single top-level directory with `src/`, `scripts/` and `tests/` in it.
struct FakeArchive {
    _dir: tempfile::TempDir,
    path: PathBuf,
    sha256: String,
}

impl FakeArchive {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().join("TypeScript-fake");
        write(&top.join("src/compiler/checker.ts"), CHECKER);
        write(&top.join("scripts/eslint/tests/rule.cjs"), "// kept\n");
        write(&top.join("tests/baselines/huge.ts"), "// not unpacked\n");

        let path = dir.path().join("archive.tar.gz");
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&path)
            .arg("-C")
            .arg(dir.path())
            .arg("TypeScript-fake")
            .status()
            .unwrap();
        assert!(status.success(), "tar failed to build the fake archive");

        let output = Command::new("shasum")
            .args(["-a", "256"])
            .arg(&path)
            .output()
            .unwrap();
        let sha256 = String::from_utf8(output.stdout)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_string();

        Self {
            _dir: dir,
            path,
            sha256,
        }
    }

    fn url(&self) -> String {
        format!("file://{}", self.path.display())
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn run_script(cache: &Path, envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new("sh");
    command.arg(SCRIPT).arg(cache);
    for name in [
        "WEBCYCLONE_FIXTURES_URL",
        "WEBCYCLONE_FIXTURES_SHA256",
        "WEBCYCLONE_FIXTURES_BIG_LINES",
    ] {
        command.env_remove(name);
    }
    command.envs(envs.iter().copied());
    command.output().unwrap()
}

fn entries(dir: &Path) -> Vec<String> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn stage0_step2_checksum_mismatch_fails_and_leaves_no_unpacked_data() {
    let archive = FakeArchive::new();
    let cache = tempfile::tempdir().unwrap();
    let cache_dir = cache.path().join("fixtures");

    // The pinned checksum of the real archive stays in force, so the fake one
    // must be rejected.
    let output = run_script(&cache_dir, &[("WEBCYCLONE_FIXTURES_URL", &archive.url())]);

    assert!(!output.status.success(), "a bad checksum must fail the run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("checksum mismatch"), "stderr: {stderr}");
    assert!(stderr.contains(&archive.sha256), "stderr: {stderr}");
    assert_eq!(
        entries(&cache_dir),
        Vec::<String>::new(),
        "nothing may be left in the cache: no sources, no big.ts, no temporary files"
    );
}

#[test]
fn stage0_step2_verified_archive_builds_big_ts_and_a_second_run_downloads_nothing() {
    let archive = FakeArchive::new();
    let cache = tempfile::tempdir().unwrap();
    let cache_dir = cache.path().join("fixtures");
    let url = archive.url();
    let envs = [
        ("WEBCYCLONE_FIXTURES_URL", url.as_str()),
        ("WEBCYCLONE_FIXTURES_SHA256", archive.sha256.as_str()),
        ("WEBCYCLONE_FIXTURES_BIG_LINES", "6"),
    ];

    let output = run_script(&cache_dir, &envs);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert_eq!(
        fs::read_to_string(cache_dir.join("big.ts")).unwrap(),
        format!("{CHECKER}{CHECKER}"),
        "big.ts is checker.ts glued twice"
    );
    assert!(
        cache_dir
            .join("typescript/src/compiler/checker.ts")
            .is_file()
    );
    assert!(
        cache_dir
            .join("typescript/scripts/eslint/tests/rule.cjs")
            .is_file(),
        "only the top-level tests/ directory is skipped"
    );
    assert!(!cache_dir.join("typescript/tests").exists());
    assert_eq!(entries(&cache_dir), [".complete", "big.ts", "typescript"]);

    // With the archive gone a download would fail, so a successful second run
    // proves that nothing was downloaded.
    fs::remove_file(&archive.path).unwrap();
    let output = run_script(&cache_dir, &envs);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("up to date"), "stdout: {stdout}");
    assert!(!stdout.contains("downloading"), "stdout: {stdout}");
}

#[test]
fn stage0_step2_wrong_line_count_fails_and_leaves_no_unpacked_data() {
    let archive = FakeArchive::new();
    let cache = tempfile::tempdir().unwrap();
    let cache_dir = cache.path().join("fixtures");
    let url = archive.url();

    // The real expectation (108 868 lines) stays in force; the fake file has 6.
    let output = run_script(
        &cache_dir,
        &[
            ("WEBCYCLONE_FIXTURES_URL", url.as_str()),
            ("WEBCYCLONE_FIXTURES_SHA256", archive.sha256.as_str()),
        ],
    );

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("big.ts has 6 lines, expected 108868"),
        "stderr: {stderr}"
    );
    assert_eq!(entries(&cache_dir), Vec::<String>::new());
}

#[test]
fn stage0_step2_download_failure_fails_and_leaves_no_unpacked_data() {
    let cache = tempfile::tempdir().unwrap();
    let cache_dir = cache.path().join("fixtures");
    let missing = format!("file://{}/missing.tar.gz", cache.path().display());

    let output = run_script(&cache_dir, &[("WEBCYCLONE_FIXTURES_URL", &missing)]);

    assert!(!output.status.success());
    assert_eq!(entries(&cache_dir), Vec::<String>::new());
}
