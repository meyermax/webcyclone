//! `scripts/get-macos.sh`, the script other people install a release with (docs/decisions/0121), run against disk
//! images the test makes: it installs the application of the image, replaces the one that was there only by a whole
//! one, and installs nothing when the image is not the one named, when it holds something else, when something else
//! has the name of the application, and while the application runs. The network is not used: `WEBCYCLONE_IMAGE`
//! names the image.

use std::{
    os::unix::process::CommandExt as _,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use crate::workspace;

const SCRIPT: &str = "scripts/get-macos.sh";

/// A directory with `WebCyclone.app` of an identifier and a version, and a disk image made of it.
fn image(directory: &Path, name: &str, identifier: &str, version: &str) -> PathBuf {
    let folder = directory.join(name);
    bundle(&folder.join("WebCyclone.app"), identifier, version);
    let image = directory.join(format!("{name}.dmg"));
    let made = Command::new("/usr/bin/hdiutil")
        .args(["create", "-quiet", "-fs", "HFS+", "-format", "UDZO"])
        .arg("-srcfolder")
        .arg(&folder)
        .arg(&image)
        .output()
        .unwrap();
    assert!(made.status.success(), "hdiutil makes the image: {made:?}");
    image
}

fn bundle(app: &Path, identifier: &str, version: &str) {
    std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
         <key>CFBundleIdentifier</key><string>{identifier}</string>\
         <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
    );
    std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    std::fs::write(
        app.join("Contents/MacOS/webcyclone-bin"),
        "#!/bin/sh\nexec /bin/sleep 60\n",
    )
    .unwrap();
}

fn sha256(file: &Path) -> String {
    let output = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(file)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    text.split_whitespace().next().unwrap().to_owned()
}

/// The script with an image and, when given, the SHA-256 it must have, into `destination`.
fn get(image: &Path, sha256: Option<&str>, destination: &Path) -> Output {
    let mut command = Command::new("/bin/sh");
    command
        .arg(workspace::root().join(SCRIPT))
        .arg(destination)
        .env("WEBCYCLONE_IMAGE", image)
        .env_remove("WEBCYCLONE_SHA256")
        .env_remove("WEBCYCLONE_VERSION")
        .stdin(Stdio::null());
    if let Some(sha256) = sha256 {
        command.env("WEBCYCLONE_SHA256", sha256);
    }
    command.output().unwrap()
}

fn version_in(destination: &Path) -> String {
    let plist =
        std::fs::read_to_string(destination.join("WebCyclone.app/Contents/Info.plist")).unwrap();
    let (_, rest) = plist
        .split_once("<key>CFBundleShortVersionString</key><string>")
        .unwrap();
    rest.split('<').next().unwrap().to_owned()
}

fn names_in(destination: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(destination)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// SEC-3, REL-1: the script installs the application of the image it was told, replaces the one that was there, and
/// leaves that one as it was when the image is another one than named or holds something else.
#[test]
fn sec3_rel1_the_release_script_installs_the_image_it_was_told_and_nothing_else() {
    let work = tempfile::tempdir().unwrap();
    let work = work.path().canonicalize().unwrap();
    let first = image(&work, "first", "dev.webcyclone.app", "1.0.0");
    let second = image(&work, "second", "dev.webcyclone.app", "2.0.0");
    let other = image(&work, "other", "com.example.other", "3.0.0");
    let destination = work.join("Applications");
    std::fs::create_dir(&destination).unwrap();

    let output = get(&first, Some(&sha256(&first)), &destination);
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(version_in(&destination), "1.0.0");
    let told = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        told.contains("WebCyclone 1.0.0"),
        "it says what it installed: {told}"
    );

    let output = get(&second, Some(&sha256(&second)), &destination);
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(
        version_in(&destination),
        "2.0.0",
        "the one that was there is replaced"
    );

    // An image that is not the one named.
    let output = get(&first, Some(&sha256(&second)), &destination);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        said(&output).contains("its SHA-256 is"),
        "{}",
        said(&output)
    );
    assert_eq!(
        version_in(&destination),
        "2.0.0",
        "nothing is installed of it"
    );

    // An image with something else under the name of the application.
    let output = get(&other, Some(&sha256(&other)), &destination);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        said(&output).contains("holds no WebCyclone.app"),
        "{}",
        said(&output)
    );
    assert_eq!(version_in(&destination), "2.0.0");

    assert_eq!(
        names_in(&destination),
        ["WebCyclone.app"],
        "nothing half copied stays"
    );
    let mounted = Command::new("/usr/bin/hdiutil")
        .arg("info")
        .output()
        .unwrap();
    let mounted = String::from_utf8_lossy(&mounted.stdout).into_owned();
    assert!(
        !mounted.contains(work.to_str().unwrap()),
        "no image is left mounted: {mounted}"
    );
}

/// REL-1: what is not WebCyclone is left alone though it has its name, and a WebCyclone that runs is not replaced
/// under itself.
#[test]
fn rel1_the_release_script_replaces_neither_another_application_nor_one_that_runs() {
    let work = tempfile::tempdir().unwrap();
    let work = work.path().canonicalize().unwrap();
    let new = image(&work, "new", "dev.webcyclone.app", "2.0.0");

    let with_another = work.join("with-another");
    bundle(
        &with_another.join("WebCyclone.app"),
        "com.example.other",
        "9.0.0",
    );
    let output = get(&new, None, &with_another);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        said(&output).contains("is not WebCyclone"),
        "{}",
        said(&output)
    );
    assert_eq!(version_in(&with_another), "9.0.0", "it is left alone");

    let with_running = work.join("with-running");
    let app = with_running.join("WebCyclone.app");
    bundle(&app, "dev.webcyclone.app", "1.0.0");
    // A program that stays, with the path of the application's program as the name it runs under.
    let mut running = Command::new("/bin/sleep")
        .arg("60")
        .arg0(app.join("Contents/MacOS/webcyclone-bin"))
        .spawn()
        .unwrap();
    let output = get(&new, None, &with_running);
    let _ = running.kill();
    let _ = running.wait();
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    assert!(said(&output).contains("quit it"), "{}", said(&output));
    assert_eq!(
        version_in(&with_running),
        "1.0.0",
        "the one that runs stays"
    );

    // Once it has ended, it is replaced.
    let output = get(&new, None, &with_running);
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(version_in(&with_running), "2.0.0");
}

/// SEC-3 (docs/decisions/0121): a download goes over https only, also after a redirect; the script asks for no
/// rights of an administrator, takes no mark off any file and asks the system to skip no check.
#[test]
fn sec3_the_release_script_downloads_over_https_and_switches_nothing_off() {
    let script = std::fs::read_to_string(workspace::root().join(SCRIPT)).unwrap();
    for needed in [
        "--proto '=https'",
        "--proto-redir '=https'",
        "--tlsv1.2",
        "--max-filesize",
    ] {
        assert!(script.contains(needed), "{SCRIPT} downloads with {needed}");
    }
    for forbidden in ["sudo", "xattr", "spctl", "--insecure", "http://"] {
        assert!(!script.contains(forbidden), "{SCRIPT} has no {forbidden}");
    }
    assert!(
        script.trim_end().ends_with("main \"$@\""),
        "the last line calls the function that is the whole script: a broken download of it runs nothing"
    );
}
