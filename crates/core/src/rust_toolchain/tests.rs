//! The toolchain of Rust: its data against the repository and the channel, the question to the person, the download
//! and the layout from small archives of the same format that a fetcher of the test serves — no test goes to the
//! network —, a stop, a refusal of the system, the answers of other programs.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use sha2::{Digest, Sha512};
use tar::EntryType;

use super::*;
use crate::{
    downloads::Fetch,
    testing::{ManualRuntime, Pool, eventually, wait},
};

/// Serves bytes at addresses; counts what it was asked.
#[derive(Default)]
struct Offer {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    asked: AtomicUsize,
}

impl Fetch for Offer {
    fn fetch(&self, url: &str, file: &Path, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let files = self.files.lock().unwrap();
        let bytes = files
            .get(url)
            .ok_or("curl: (22) The requested URL returned error: 404")?;
        fs::write(file, bytes).map_err(|error| error.to_string())
    }
}

/// Never ends by itself.
#[derive(Default)]
struct Hang {
    started: AtomicBool,
    saw_cancel: AtomicBool,
}

impl Fetch for Hang {
    fn fetch(&self, _url: &str, file: &Path, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        fs::write(file, b"part of it").unwrap();
        self.started.store(true, Ordering::SeqCst);
        while !cancelled() {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.saw_cancel.store(true, Ordering::SeqCst);
        Err("the download was cancelled".into())
    }
}

/// A `.tar.gz` of rust-installer: one directory `top` with `components` and `<component>/manifest.in`.
fn archive(top: &str, component: &str, manifest: &str, files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut add = |path: String, bytes: &[u8], mode: u32| {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(mode);
        header.set_entry_type(EntryType::Regular);
        builder.append_data(&mut header, path, bytes).unwrap();
    };
    add(
        format!("{top}/components"),
        format!("{component}\n").as_bytes(),
        0o644,
    );
    add(format!("{top}/rust-installer-version"), b"3\n", 0o644);
    add(
        format!("{top}/{component}/manifest.in"),
        manifest.as_bytes(),
        0o644,
    );
    for (path, bytes, mode) in files {
        add(format!("{top}/{component}/{path}"), bytes, *mode);
    }
    let tar = builder.into_inner().unwrap();
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gzip, &tar).unwrap();
    gzip.finish().unwrap()
}

fn sha512(bytes: &[u8]) -> String {
    crate::downloads::to_base64(&Sha512::digest(bytes))
}

/// A toolchain of `version` made of three small archives, and what serves them.
fn toolchain_of(version: &str) -> (Pinned, BTreeMap<String, Vec<u8>>) {
    let rustc = archive(
        &format!("rustc-{version}-test-host"),
        "rustc",
        "file:bin/rustc\nfile:lib/librustc_driver.dylib\n",
        &[
            ("bin/rustc", b"#!/bin/sh\necho rustc\n", 0o755),
            ("lib/librustc_driver.dylib", b"driver", 0o644),
        ],
    );
    let cargo = archive(
        &format!("cargo-{version}-test-host"),
        "cargo",
        "file:bin/cargo\nfile:share/doc/cargo/README.md\n",
        &[
            ("bin/cargo", b"#!/bin/sh\necho cargo\n", 0o755),
            ("share/doc/cargo/README.md", b"cargo", 0o644),
        ],
    );
    let std = archive(
        &format!("rust-std-{version}-wasm32-wasip2"),
        "rust-std-wasm32-wasip2",
        "dir:lib/rustlib/wasm32-wasip2\n",
        &[
            ("lib/rustlib/wasm32-wasip2/lib/libstd.rlib", b"std", 0o644),
            (
                "lib/rustlib/wasm32-wasip2/lib/self-contained/crt1.o",
                b"crt",
                0o644,
            ),
        ],
    );
    let mut served = BTreeMap::new();
    let mut archives = Vec::new();
    for (package, target, bytes) in [
        ("rustc", "test-host", rustc),
        ("cargo", "test-host", cargo),
        ("rust-std", "wasm32-wasip2", std),
    ] {
        let url =
            format!("https://static.rust-lang.org/dist/test/{package}-{version}-{target}.tar.gz");
        archives.push(Archive {
            package: package.into(),
            target: target.into(),
            url: url.clone(),
            sha256: "-".into(),
            sha512: sha512(&bytes),
            bytes: bytes.len() as u64,
            installed_bytes: 10,
        });
        served.insert(url, bytes);
    }
    let pinned = Pinned {
        version: version.into(),
        host: "test-host".into(),
        archives,
    };
    (pinned, served)
}

struct Fixture {
    dir: PathBuf,
    runtime: Arc<Pool>,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "webcyclone-toolchain-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self {
            dir: dir.canonicalize().unwrap(),
            runtime: Pool::new(2),
        }
    }

    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }

    /// A process of WebCyclone with this toolchain: it reads the answers when it starts.
    fn start(&self, pinned: &Pinned, fetch: Arc<dyn Fetch>) -> RustToolchain {
        let toolchain = RustToolchain::with_pinned(
            pinned.clone(),
            Some(&self.data()),
            fetch,
            None,
            self.runtime.clone(),
        );
        toolchain.read_now();
        toolchain
    }

    /// The files under `dir`, relative, sorted.
    fn files(dir: &Path) -> Vec<String> {
        let mut found = Vec::new();
        fn walk(dir: &Path, base: &Path, found: &mut Vec<String>) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    walk(&path, base, found);
                } else {
                    found.push(path.strip_prefix(base).unwrap().display().to_string());
                }
            }
        }
        walk(dir, dir, &mut found);
        found.sort();
        found
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn offer(served: &BTreeMap<String, Vec<u8>>) -> Arc<Offer> {
    let offer = Arc::new(Offer::default());
    *offer.files.lock().unwrap() = served.clone();
    offer
}

/// AG-13: the toolchain of the application is the version of `rust-toolchain.toml` of the repository, three archives
/// — `rustc` and `cargo` of this machine and the standard library of `wasm32-wasip2` —, whose addresses and sha256 are
/// the lines of the manifest of its channel kept next to it (the script of the update compares them with the server,
/// not the test); its sha512 are of 64 bytes; what the person is told is the sum of its archives.
#[test]
fn ag13_the_toolchain_is_the_version_of_the_repository_with_the_archives_of_its_channel() {
    let pinned = Pinned::of_this_build();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rust-toolchain.toml");
    let repository: toml::Table = fs::read_to_string(repository).unwrap().parse().unwrap();
    assert_eq!(
        repository["toolchain"]["channel"].as_str(),
        Some(pinned.version.as_str()),
        "rust-toolchain.toml and toolchain.toml name other versions: run scripts/update-rust-toolchain.sh"
    );
    assert_eq!(pinned.host, "aarch64-apple-darwin");
    let parts: Vec<(&str, &str)> = pinned
        .archives
        .iter()
        .map(|archive| (archive.package.as_str(), archive.target.as_str()))
        .collect();
    assert_eq!(
        parts,
        [
            ("rustc", "aarch64-apple-darwin"),
            ("cargo", "aarch64-apple-darwin"),
            ("rust-std", "wasm32-wasip2"),
        ]
    );
    let channel: toml::Table = include_str!("channel-rust.toml").parse().unwrap();
    let packages = channel["pkg"].as_table().unwrap();
    for archive in &pinned.archives {
        let package = packages[&archive.package].as_table().unwrap();
        let line = package["target"][&archive.target].as_table().unwrap();
        assert_eq!(
            line["available"].as_bool(),
            Some(true),
            "{}",
            archive.package
        );
        assert_eq!(
            line["url"].as_str(),
            Some(archive.url.as_str()),
            "{}",
            archive.package
        );
        assert_eq!(
            line["hash"].as_str(),
            Some(archive.sha256.as_str()),
            "{}",
            archive.package
        );
        assert!(archive.url.ends_with(".tar.gz"), "{}", archive.url);
        let digest = crate::downloads::from_base64(&archive.sha512).unwrap();
        assert_eq!(digest.len(), 64, "the sha512 of {}", archive.package);
        // Every package of the channel is of the one commit of the compiler.
        assert_eq!(
            package["git_commit_hash"].as_str(),
            packages["rustc"]["git_commit_hash"].as_str()
        );
    }
    let version = packages["rustc"]["version"].as_str().unwrap();
    assert!(
        version.starts_with(&format!("{} (", pinned.version)),
        "{version}"
    );
    // What the question says (decimal megabytes, as the system shows sizes).
    assert_eq!(pinned.download_bytes() / 1_000_000, 138);
    assert_eq!(pinned.installed_bytes() / 1_000_000, 432);
    assert_eq!(pinned.name(), "rust-1.100.0-aarch64-apple-darwin");
}

/// AG-13: without the consent of the person nothing is downloaded: what needs the toolchain gets
/// `port.toolchain-missing` with what to do, and the window is asked to put the question; "Don't Download" leaves it
/// so, and the next need asks again.
#[test]
fn ag13_nothing_is_downloaded_without_the_consent_of_a_person() {
    let fixture = Fixture::new("no-consent");
    let (pinned, served) = toolchain_of("9.9.9");
    let offer = offer(&served);
    let toolchain = fixture.start(&pinned, offer.clone());
    let mut updates = toolchain.subscribe();
    assert_eq!(toolchain.state(), ToolchainState::Missing);
    assert!(!toolchain.is_asking());

    let error = toolchain.require().unwrap_err();
    assert_eq!(error.code, "port.toolchain-missing");
    assert!(error.fix.contains("ask the person"), "{error:?}");
    assert!(toolchain.is_asking());
    assert!(
        !updates.try_next().is_empty(),
        "the window hears that it should ask"
    );
    toolchain.declined_by_person();
    assert!(!toolchain.is_asking());
    assert!(toolchain.require().is_err());
    assert!(toolchain.is_asking(), "the next need asks again");

    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        offer.asked.load(Ordering::SeqCst),
        0,
        "something was downloaded"
    );
    assert_eq!(toolchain.state(), ToolchainState::Missing);
    assert!(!fixture.data().join("downloads").exists());
    assert!(!fixture.data().join(TOOLCHAINS).exists());
    assert!(!fixture.data().join(CONSENT_FILE).exists());
    // What the question says.
    let question = toolchain.question();
    assert_eq!(question.version, "9.9.9");
    assert_eq!(question.server, "static.rust-lang.org");
    assert_eq!(question.files.len(), 3);
    assert_eq!(question.download_bytes, pinned.download_bytes());
    // The room there is, though the directory is not there yet (docs/decisions/0214).
    assert!(question.free_bytes.is_some_and(|free| free > 0));
    let mut full = question.clone();
    full.free_bytes = Some(full.download_bytes + full.installed_bytes);
    assert!(full.has_room());
    full.free_bytes = full.free_bytes.map(|bytes| bytes - 1);
    assert!(!full.has_room());
    full.free_bytes = None;
    assert!(
        full.has_room(),
        "the system did not say: the person decides"
    );
    assert_eq!(
        question.place,
        Some(fixture.data().join("toolchains/rust-9.9.9-test-host"))
    );
}

/// AG-13: when the person allows it, the archives are downloaded and their files laid out by their manifests — the
/// `file:` and the `dir:` lines — into the root, which is there only when complete; the downloads are gone then, the
/// answer is in the data directory, and what needs the toolchain gets its root.
#[test]
fn ag13_an_allowed_toolchain_is_downloaded_and_laid_out_by_the_manifests_of_its_archives() {
    let fixture = Fixture::new("allowed");
    let (pinned, served) = toolchain_of("9.9.9");
    let offer = offer(&served);
    let toolchain = fixture.start(&pinned, offer.clone());
    assert!(toolchain.require().is_err());
    let written = toolchain.allowed_by_person();
    assert!(!toolchain.is_asking());
    let root = wait(toolchain.installed()).unwrap();
    wait(written).unwrap();
    assert_eq!(root, fixture.data().join("toolchains/rust-9.9.9-test-host"));
    assert_eq!(
        Fixture::files(&root),
        [
            "bin/cargo",
            "bin/rustc",
            "lib/librustc_driver.dylib",
            "lib/rustlib/wasm32-wasip2/lib/libstd.rlib",
            "lib/rustlib/wasm32-wasip2/lib/self-contained/crt1.o",
            "share/doc/cargo/README.md",
        ]
    );
    let output = std::process::Command::new(root.join("bin/cargo"))
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"cargo\n", "a program stays a program");
    assert_eq!(toolchain.state(), ToolchainState::Installed(root.clone()));
    assert_eq!(toolchain.require().unwrap(), root);
    assert_eq!(offer.asked.load(Ordering::SeqCst), 3);
    assert_eq!(
        Fixture::files(&fixture.data().join("downloads")),
        Vec::<String>::new()
    );
    let toolchains: Vec<_> = fs::read_dir(fixture.data().join(TOOLCHAINS))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(
        toolchains.len(),
        1,
        "no partial layout is left: {toolchains:?}"
    );
    let answers = fs::read_to_string(fixture.data().join(CONSENT_FILE)).unwrap();
    assert!(answers.contains("\"rust-9.9.9-test-host\""), "{answers}");
}

/// AG-13: the "yes" is remembered for its version: after a download that failed, the next process downloads it
/// again without a question; another version asks again, and when it is installed, the old one is removed.
#[test]
fn ag13_the_answer_is_remembered_for_its_version_and_a_new_version_asks_again() {
    let fixture = Fixture::new("remembered");
    let (pinned, mut served) = toolchain_of("9.9.9");
    let cargo = served.remove(&pinned.archives[1].url).unwrap();
    let broken = offer(&served);
    let first = fixture.start(&pinned, broken);
    wait(first.allowed_by_person()).unwrap();
    let error = wait(first.installed()).unwrap_err();
    assert_eq!(error.code, "downloads.failed", "{error:?}");
    assert_eq!(
        first.failed().map(|failed| failed.code),
        Some("downloads.failed".to_owned())
    );
    assert_eq!(first.state(), ToolchainState::Missing);

    served.insert(pinned.archives[1].url.clone(), cargo);
    let second = fixture.start(&pinned, offer(&served));
    let error = second.require().unwrap_err();
    assert!(
        !second.is_asking(),
        "the person allowed this version: {error:?}"
    );
    assert_eq!(error.code, "port.toolchain-missing");
    let old_root = wait(second.installed()).unwrap();

    let (newer, newer_served) = toolchain_of("9.9.10");
    let third = fixture.start(&newer, offer(&newer_served));
    assert!(third.require().is_err());
    assert!(third.is_asking(), "a new version is a new question");
    wait(third.allowed_by_person()).unwrap();
    let new_root = wait(third.installed()).unwrap();
    assert!(new_root.join("bin/cargo").is_file());
    assert!(!old_root.exists(), "the old version is left");
}

/// AG-5, docs/decisions/0108: a process believes the answers as it finds them when it starts: a name another program
/// writes into the file later is not allowed in it, the next process takes it; a name taken out is not allowed from
/// the next look.
#[test]
fn ag5_ag13_an_answer_another_program_writes_counts_only_from_the_next_start() {
    let fixture = Fixture::new("other-program");
    let (pinned, served) = toolchain_of("9.9.9");
    let offer = offer(&served);
    let running = fixture.start(&pinned, offer.clone());
    fs::create_dir_all(fixture.data()).unwrap();
    fs::write(
        fixture.data().join(CONSENT_FILE),
        "allowed = [\"rust-9.9.9-test-host\"]\n",
    )
    .unwrap();
    assert!(!running.is_allowed());
    assert!(running.require().is_err());
    assert!(running.is_asking(), "the line of another program was taken");
    assert_eq!(offer.asked.load(Ordering::SeqCst), 0);

    let next = fixture.start(&pinned, Arc::new(Offer::default()));
    assert!(next.is_allowed());
    fs::write(fixture.data().join(CONSENT_FILE), "allowed = []\n").unwrap();
    assert!(!next.is_allowed(), "a name taken out of the file");
}

/// AG-13, UI-10: the install is an operation of the process; its button stops the download, nothing is installed and
/// nothing is left of it; when the application quits, the install stops and none begins.
#[test]
fn ag13_ui10_the_install_is_an_operation_a_person_stops() {
    let fixture = Fixture::new("stopped");
    let (pinned, _) = toolchain_of("9.9.9");
    let hang = Arc::new(Hang::default());
    let runtime = ManualRuntime::new();
    let operations = Operations::new(runtime.clone());
    let toolchain = RustToolchain::with_pinned(
        pinned.clone(),
        Some(&fixture.data()),
        hang.clone(),
        Some(operations.clone()),
        fixture.runtime.clone(),
    );
    toolchain.read_now();
    drop(toolchain.allowed_by_person());
    assert_eq!(toolchain.state(), ToolchainState::Downloading);
    eventually(|| hang.started.load(Ordering::SeqCst));
    runtime.advance(Duration::from_millis(600));
    let shown = operations.shown("en", None);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(
        shown[0].title,
        crate::operations::ShownText::Core(crate::operations::CoreText::InstallingRust {
            version: "9.9.9".into()
        })
    );
    assert!(shown[0].can_stop);
    assert!(operations.stop(shown[0].id));
    let error = wait(toolchain.installed()).unwrap_err();
    assert!(error.message.contains("cancelled"), "{error:?}");
    assert!(hang.saw_cancel.load(Ordering::SeqCst));
    assert_eq!(toolchain.state(), ToolchainState::Missing);
    assert_eq!(
        Fixture::files(&fixture.data().join("downloads")),
        Vec::<String>::new()
    );

    let quitting = RustToolchain::with_pinned(
        pinned,
        Some(&fixture.data()),
        hang.clone(),
        None,
        fixture.runtime.clone(),
    );
    quitting.read_now();
    hang.saw_cancel.store(false, Ordering::SeqCst);
    assert!(quitting.install());
    eventually(|| quitting.state() == ToolchainState::Downloading);
    quitting.quit();
    assert!(wait(quitting.installed()).is_err());
    assert!(
        !quitting.install(),
        "an install begins after the end of the application"
    );
}

/// REL-1 (docs/decisions/0114): a layout the system refused this process is done again whole, and the toolchain is
/// installed.
#[test]
fn ag13_rel1_a_layout_the_system_refuses_is_done_again() {
    let fixture = Fixture::new("refused");
    let (pinned, served) = toolchain_of("9.9.9");
    let toolchain = fixture.start(&pinned, offer(&served));
    let toolchains = fixture.data().join(TOOLCHAINS);
    fs::create_dir_all(&toolchains).unwrap();
    let refusal = crate::writes::refuse_times(&toolchains, 1, 1);
    drop(toolchain.allowed_by_person());
    eventually(|| !crate::writes::waiting().is_empty());
    let waiting = crate::writes::waiting();
    assert_eq!(
        waiting[0].file,
        toolchains.join(pinned.name()),
        "{waiting:?}"
    );
    let root = wait(toolchain.installed()).unwrap();
    assert!(root.join("bin/rustc").is_file());
    drop(refusal);
}

/// SEC-3: an archive whose sha512 is not the one of the application, and one whose manifest leads out of its
/// directory, install nothing and write nothing outside.
#[test]
fn sec3_an_archive_that_is_not_the_one_of_the_application_installs_nothing() {
    let fixture = Fixture::new("foreign");
    let (pinned, mut served) = toolchain_of("9.9.9");
    let (_, other) = toolchain_of("6.6.6");
    let rustc_url = pinned.archives[0].url.clone();
    let foreign = other.values().next().unwrap().clone();
    let genuine = served.insert(rustc_url.clone(), foreign).unwrap();
    let toolchain = fixture.start(&pinned, offer(&served));
    wait(toolchain.allowed_by_person()).unwrap();
    let error = wait(toolchain.installed()).unwrap_err();
    assert_eq!(error.code, "downloads.checksum", "{error:?}");
    assert_eq!(toolchain.state(), ToolchainState::Missing);

    // Its sha512 is in the data, its manifest leads out.
    let evil = archive(
        "rustc-9.9.9-test-host",
        "rustc",
        "file:bin/rustc\nfile:../../../../outside\n",
        &[("bin/rustc", b"x", 0o755)],
    );
    let mut evil_pinned = pinned.clone();
    evil_pinned.archives[0].sha512 = sha512(&evil);
    served.insert(rustc_url, evil);
    let toolchain = fixture.start(&evil_pinned, offer(&served));
    drop(toolchain.allowed_by_person());
    let error = wait(toolchain.installed()).unwrap_err();
    assert!(error.message.contains("leads out"), "{error:?}");
    assert_eq!(toolchain.state(), ToolchainState::Missing);
    assert!(!fixture.dir.join("outside").exists());
    drop(genuine);
}
