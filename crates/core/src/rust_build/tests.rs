//! The builder: without a toolchain — the messages, the copy, the watchdog, the control run of the sandbox —, and on a
//! real toolchain of Rust, which `WEBCYCLONE_TEST_RUST_TOOLCHAIN` names (its root, where `bin/cargo` is): a build under
//! the sandbox, the bytes of the module, the errors with their places, the cases of reading a file of the person while
//! it compiles, the builds without end. Without the variable those tests say SKIPPED and pass.
//!
//! The set of these tests is a small one of their own: a package `plugin` with one dependency by path, `helper`, whose
//! macro `keep!` puts a text into the module (an export the module keeps).

use std::{
    os::unix::fs::{PermissionsExt as _, symlink},
    process::Command,
    sync::{Arc, Mutex},
    time::Instant,
};

use futures_lite::future;

use super::*;
use crate::testing::{ManualRuntime, wait};

/// The variable that names the root of a toolchain of Rust for the tests.
const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";

/// What a source must never get into a module or a message.
const SECRET: &str = "WC-SECRET-MARKER-4242";

/// The toolchain of the tests, or `None` with a line that the test is skipped.
fn toolchain(test: &str) -> Option<PathBuf> {
    match std::env::var_os(TOOLCHAIN).map(PathBuf::from) {
        Some(root) if root.join("bin").join("cargo").is_file() => Some(root),
        Some(root) => panic!("{TOOLCHAIN}={} has no bin/cargo", root.display()),
        None => {
            eprintln!(
                "SKIPPED {test}: {TOOLCHAIN} names no toolchain of Rust (docs/decisions/0127)"
            );
            None
        }
    }
}

/// A directory of a test with the set, the folder of a plugin, the data of the application and a secret of the person
/// outside of all of them.
struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("webcyclone-build-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let fixture = Self { dir };
        fixture.write("set/helper/Cargo.toml", HELPER_MANIFEST);
        fixture.write("set/helper/src/lib.rs", HELPER);
        fixture.write(
            "secret/person.rs",
            &format!("pub const SECRET: &str = \"{SECRET}\";\n"),
        );
        fixture.write(
            "plugin/rust/src/lib.rs",
            "helper::keep!(\"hello from the plugin\");\n",
        );
        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn sources(&self) -> PathBuf {
        self.dir.join("plugin/rust/src")
    }

    fn builds(&self) -> PathBuf {
        self.dir.join("data/builds")
    }

    fn copy(&self) -> PathBuf {
        self.builds().join("acme.port")
    }

    fn request(&self, toolchain: &Path, mode: Mode) -> BuildRequest {
        BuildRequest::new(
            "acme.port",
            &self.sources(),
            self.set("1"),
            toolchain,
            &self.builds(),
            mode,
        )
    }

    /// The set of the tests as the application would give it, of `version`.
    fn set(&self, version: &str) -> BuildSet {
        let dir = self.dir.join("set");
        BuildSet {
            cargo_toml: TEMPLATE.replace("@SET@", &dir.display().to_string()),
            cargo_lock: LOCK.to_owned(),
            cargo_config: Vec::new(),
            rustflags: vec![format!("--remap-path-prefix={}=set", dir.display())],
            version: version.to_owned(),
            dir,
        }
    }

    /// A program that writes `marker` when it runs, then runs what it was given.
    fn spy(&self, name: &str, marker: &str) -> PathBuf {
        let program = self.dir.join("spies").join(name);
        let marker = self.dir.join(marker);
        self.write(
            &format!("spies/{name}"),
            &format!(
                "#!/bin/sh\necho ran >> '{}'\nexec \"$@\"\n",
                marker.display()
            ),
        );
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    fn ran(&self, marker: &str) -> bool {
        self.dir.join(marker).exists()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

const HELPER_MANIFEST: &str = "[package]\nname = \"helper\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
    publish = false\nbuild = false\n\n[lib]\npath = \"src/lib.rs\"\n";

const HELPER: &str = r#"//! The one package of the set of the tests.
pub fn answer() -> u32 {
    // A panic the module keeps: its place names the file of the set.
    if std::hint::black_box(false) {
        panic!("never");
    }
    42
}

/// Keeps a text in the module: an export that gives its place.
#[macro_export]
macro_rules! keep {
    ($text:expr) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn webcyclone_test_kept() -> usize {
            let text: &'static str = $text;
            text.as_ptr() as usize + text.len() + $crate::answer() as usize
        }
    };
}
"#;

/// As the template of the closed set is: no build script, no programs, no unsafe code in the plugin, a workspace of
/// its own.
const TEMPLATE: &str = r#"[package]
name = "plugin"
version = "0.1.0"
edition = "2024"
publish = false
build = false
autobins = false
autoexamples = false
autotests = false
autobenches = false

[lib]
path = "src/lib.rs"
crate-type = ["cdylib"]

[dependencies]
helper = { path = "@SET@/helper" }

[lints.rust]
unsafe_code = "forbid"

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
strip = true
panic = "abort"
debug = false

[workspace]
"#;

const LOCK: &str = "# This file is automatically @generated by Cargo.\n# It is not intended for manual editing.\n\
    version = 4\n\n[[package]]\nname = \"helper\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"plugin\"\n\
    version = \"0.1.0\"\ndependencies = [\n \"helper\",\n]\n";

/// Every text of the messages: what an agent reads.
fn said(built: &Built) -> String {
    let mut text = String::new();
    for message in &built.messages {
        text.push_str(&format!("{message:?}\n"));
    }
    text
}

fn module_has(built: &Built, text: &str) -> bool {
    built.module.as_ref().is_some_and(|module| {
        let bytes = fs::read(&module.path).unwrap();
        bytes
            .windows(text.len())
            .any(|window| window == text.as_bytes())
    })
}

/// The processes whose command lines name `path`: what a build in that copy left.
fn processes_of(path: &Path) -> Vec<String> {
    let listed = Command::new("/bin/ps")
        .args(["-axo", "pid=,stat=,command="])
        .output()
        .unwrap();
    let path = path.display().to_string();
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter(|line| line.contains(&path) && !line.contains("/bin/ps"))
        .filter(|line| {
            !line
                .split_whitespace()
                .nth(1)
                .is_some_and(|stat| stat.starts_with('Z'))
        })
        .map(str::to_owned)
        .collect()
}

// Without a toolchain.

/// AG-6: what `cargo` says becomes messages with their places in `rust/src/`: a message in a macro of the set is the
/// call in the plugin, a hint has its replacement, the summaries are gone, another package is heard only for errors.
#[test]
fn ag6_the_lines_of_cargo_are_messages_with_places_in_the_sources_of_the_plugin() {
    let copy = Path::new("/data/builds/acme.port");
    let manifest = copy.join("Cargo.toml");
    let message = |level: &str, text: &str, spans: &str, children: &str, manifest: &Path| {
        format!(
            r#"{{"reason":"compiler-message","manifest_path":"{}","message":{{"level":"{level}","message":"{text}","code":null,"spans":[{spans}],"children":[{children}]}}}}"#,
            manifest.display()
        )
    };
    let span = |file: &str,
                line: u32,
                primary: bool,
                label: &str,
                replacement: &str,
                expansion: &str| {
        format!(
            r#"{{"file_name":"{file}","line_start":{line},"line_end":{line},"column_start":5,"column_end":9,"is_primary":{primary},"label":{label},"suggested_replacement":{replacement},"expansion":{expansion}}}"#
        )
    };
    let call = span("src/lib.rs", 7, false, "null", "null", "null");
    let in_set = span(
        "/set/helper/src/lib.rs",
        12,
        true,
        "\"in the macro\"",
        "null",
        &format!(r#"{{"span":{call}}}"#),
    );
    let in_other = span("src/other.rs", 3, true, "\"not found\"", "null", "null");
    let hint = format!(
        r#"{{"level":"help","message":"a similar name exists","spans":[{}],"children":[]}}"#,
        span("src/other.rs", 3, true, "null", "\"answer\"", "null")
    );
    let note = r#"{"level":"note","message":"defined here","spans":[],"children":[]}"#;
    let elsewhere = Path::new("/set/helper/Cargo.toml");
    let lines = [
        message("error", "in a macro", &in_set, "", &manifest),
        message("error", "cannot find function", &in_other, &format!("{hint},{note}"), &manifest),
        message("failure-note", "Some errors have detailed explanations: E0425.", "", "", &manifest),
        message("warning", "2 warnings emitted", "", "", &manifest),
        message("warning", "unused in the set", &span("/set/helper/src/lib.rs", 1, true, "null", "null", "null"), "", elsewhere),
        r#"{"reason":"compiler-artifact","manifest_path":"/data/builds/acme.port/Cargo.toml","filenames":["/x/plugin.wasm"]}"#.to_owned(),
        r#"{"reason":"compiler-artifact","manifest_path":"/set/helper/Cargo.toml","filenames":["/x/libhelper.rlib"]}"#.to_owned(),
        "not json".to_owned(),
    ];
    let read = messages::read(&lines.join("\n"), &manifest, copy);
    assert_eq!(read.artifacts, ["/x/plugin.wasm"]);
    let place = |path: &str, line: u32| Place {
        path: path.into(),
        line,
        column: 5,
        end_line: line,
        end_column: 9,
    };
    assert_eq!(
        read.messages,
        [
            Message {
                level: Level::Error,
                code: None,
                message: "in a macro".into(),
                place: Some(place("rust/src/lib.rs", 7)),
                label: None,
                hints: Vec::new(),
            },
            Message {
                level: Level::Error,
                code: None,
                message: "cannot find function".into(),
                place: Some(place("rust/src/other.rs", 3)),
                label: Some("not found".into()),
                hints: vec![
                    Hint {
                        level: Level::Help,
                        message: "a similar name exists".into(),
                        place: Some(place("rust/src/other.rs", 3)),
                        replacement: Some("answer".into()),
                    },
                    Hint {
                        level: Level::Note,
                        message: "defined here".into(),
                        place: None,
                        replacement: None,
                    },
                ],
            },
        ]
    );
}

/// SEC-1: no sandbox, no build — a program that is not there, or one that does not refuse what the profile refuses,
/// is `port.no-sandbox`, and `cargo` never runs.
#[test]
fn sec1_without_a_sandbox_that_refuses_there_is_no_build() {
    let fixture = Fixture::new("no-sandbox");
    // Not a toolchain: nothing may run anyway.
    let toolchain = fixture.dir.join("toolchain");
    fs::create_dir_all(toolchain.join("bin")).unwrap();
    let cargo = fixture.spy("cargo-spy", "cargo-ran");
    fs::rename(cargo, toolchain.join("bin/cargo")).unwrap();
    let mut request = fixture.request(&toolchain, Mode::Build);

    request.sandbox = fixture.dir.join("no/sandbox-exec");
    let error = build(&request, &Stop::new()).unwrap_err();
    assert_eq!(error.code, "port.no-sandbox", "{error:?}");
    assert!(error.message.contains("no/sandbox-exec"), "{error:?}");

    // A sandbox that runs the command and refuses nothing.
    fixture.write(
        "lax/sandbox-exec",
        "#!/bin/sh\nwhile [ \"$1\" = -p ] || [ \"$1\" = -D ]; do shift 2; done\nexec \"$@\"\n",
    );
    let lax = fixture.dir.join("lax/sandbox-exec");
    fs::set_permissions(&lax, fs::Permissions::from_mode(0o755)).unwrap();
    request.sandbox = lax;
    let error = build(&request, &Stop::new()).unwrap_err();
    assert_eq!(error.code, "port.no-sandbox", "{error:?}");
    assert!(error.message.contains("let a build read"), "{error:?}");

    // One that does not take the profile.
    fixture.write(
        "broken/sandbox-exec",
        "#!/bin/sh\necho 'profile: syntax error' >&2\nexit 65\n",
    );
    let broken = fixture.dir.join("broken/sandbox-exec");
    fs::set_permissions(&broken, fs::Permissions::from_mode(0o755)).unwrap();
    request.sandbox = broken;
    let error = build(&request, &Stop::new()).unwrap_err();
    assert_eq!(error.code, "port.no-sandbox", "{error:?}");
    assert!(
        error.message.contains("does not take the profile"),
        "{error:?}"
    );

    assert!(!fixture.ran("cargo-ran"), "cargo ran without the sandbox");
    assert!(
        !fixture.copy().exists(),
        "no copy is made without a sandbox"
    );
    // The real one works here.
    #[cfg(target_os = "macos")]
    sandbox_works(&fixture.builds()).unwrap();
    let left: Vec<_> = fs::read_dir(fixture.builds()).unwrap().flatten().collect();
    assert!(left.is_empty(), "the control runs leave nothing: {left:?}");
}

/// SEC-1: under the profile the network is closed: a local port that answers outside of it does not inside.
#[cfg(target_os = "macos")]
#[test]
fn sec1_a_build_has_no_network() {
    let fixture = Fixture::new("network");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let connect = |sandboxed: bool| {
        let usr_bin = Path::new("/usr/bin");
        let inside = fixture.dir.join("set");
        let mut command = match sandboxed {
            true => sandbox::command(
                Path::new(SANDBOX_EXEC),
                &sandbox::Allowed {
                    toolchain: usr_bin,
                    set: &inside,
                    build: &inside,
                    target: &inside,
                },
            ),
            false => Command::new("/usr/bin/env"),
        };
        command
            .args(["/usr/bin/nc", "-z", "-w", "2", "127.0.0.1", &port])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    assert!(connect(false), "the port answers outside of the sandbox");
    assert!(!connect(true), "the port answers inside the sandbox");
}

/// AG-6: sources without `lib.rs` — none, or a link — are said with the place before `cargo` runs.
#[test]
fn ag6_sources_without_their_root_are_said_before_cargo_runs() {
    let fixture = Fixture::new("no-root");
    let toolchain = fixture.dir.join("toolchain");
    fs::create_dir_all(toolchain.join("bin")).unwrap();
    let cargo = fixture.spy("cargo-spy", "cargo-ran");
    fs::rename(cargo, toolchain.join("bin/cargo")).unwrap();
    let request = fixture.request(&toolchain, Mode::Check);
    for root in ["none", "link"] {
        fs::remove_file(fixture.sources().join("lib.rs")).unwrap();
        if root == "link" {
            fixture.write("plugin/rust/real.rs", "helper::keep!(\"x\");\n");
            symlink(
                fixture.dir.join("plugin/rust/real.rs"),
                fixture.sources().join("lib.rs"),
            )
            .unwrap();
        }
        let built = match build(&request, &Stop::new()) {
            Ok(built) => built,
            // A computer without the sandbox says that first.
            Err(error) if error.code == "port.no-sandbox" => return,
            Err(error) => panic!("{error:?}"),
        };
        assert!(!built.passed, "{root}");
        assert_eq!(built.messages.len(), 1, "{root}: {:?}", built.messages);
        let place = built.messages[0].place.clone().unwrap();
        assert_eq!(
            (place.path.as_str(), place.line),
            ("rust/src/lib.rs", 1),
            "{root}"
        );
        assert!(!fixture.ran("cargo-ran"), "{root}: cargo ran");
        fs::write(fixture.sources().join("lib.rs"), "").ok();
    }
}

/// The copy has the plain files `.rs` of the sources, in their directories, and nothing else: no link, no hidden
/// directory, no other file; what an earlier build or anybody else left at its top is gone, the empty homes are empty.
#[test]
fn sec1_the_copy_has_only_the_plain_rust_files_of_the_sources() {
    let fixture = Fixture::new("copy");
    fixture.write("plugin/rust/src/nested/deep.rs", "pub fn deep() {}\n");
    fixture.write(
        "plugin/rust/src/Cargo.toml",
        "[package]\nbuild = \"build.rs\"\n",
    );
    fixture.write(
        "plugin/rust/src/.cargo/config.toml",
        "[build]\nrustc-wrapper = \"/x\"\n",
    );
    fixture.write("plugin/rust/src/.hidden.rs", "pub fn hidden() {}\n");
    fixture.write("plugin/rust/src/notes.txt", "notes\n");
    symlink(
        fixture.dir.join("secret/person.rs"),
        fixture.sources().join("outside.rs"),
    )
    .unwrap();
    symlink(fixture.dir.join("secret"), fixture.sources().join("linked")).unwrap();
    fixture.write("data/builds/acme.port/build.rs", "fn main() {}\n");
    fixture.write(
        "data/builds/acme.port/.cargo/config.toml",
        "[build]\nrustc-wrapper = \"/x\"\n",
    );
    fixture.write(
        "data/builds/acme.port/cargo-home/config.toml",
        "[build]\nrustc-wrapper = \"/x\"\n",
    );
    fixture.write("data/builds/acme.port/src/stale.rs", "pub fn stale() {}\n");
    fixture.write(
        "data/builds/acme.port/target/wasm32-wasip2/release/plugin.wasm",
        "old module",
    );
    let request = fixture.request(&fixture.dir.join("toolchain"), Mode::Build);
    let copy = prepare(&request).unwrap();
    let mut found = Vec::new();
    fn walk(dir: &Path, base: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(base).unwrap().display().to_string();
            if entry.file_type().unwrap().is_dir() {
                found.push(format!("{name}/"));
                walk(&path, base, found);
            } else {
                found.push(name);
            }
        }
    }
    walk(&copy, &copy, &mut found);
    found.sort();
    assert_eq!(
        found,
        [
            "Cargo.lock",
            "Cargo.toml",
            "cargo-home/",
            "home/",
            "src/",
            "src/lib.rs",
            "src/nested/",
            "src/nested/deep.rs",
            "target/",
            "target/webcyclone-set",
            "tmp/",
        ]
    );
    let manifest = fs::read_to_string(copy.join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains(&format!(
            "path = \"{}/helper\"",
            fixture.dir.join("set").display()
        )),
        "{manifest}"
    );
}

/// AG-13 (docs/decisions/0126, question 1): the `target` of a copy is for one version of the set — cargo takes the SDK
/// of a new set, of the same version, for the old one —: a build with another set starts with an empty `target`, a
/// build with the same set keeps it.
#[test]
fn ag13_the_target_of_a_copy_is_for_one_version_of_the_set() {
    let fixture = Fixture::new("target-of-a-set");
    let mut request = fixture.request(&fixture.dir.join("toolchain"), Mode::Build);
    let target = fixture.copy().join("target");
    fixture.write("data/builds/acme.port/target/before-any-set", "x");
    prepare(&request).unwrap();
    assert!(
        !target.join("before-any-set").exists(),
        "a target of no known set is kept"
    );
    assert_eq!(
        fs::read_to_string(target.join("webcyclone-set")).unwrap(),
        "1"
    );
    fixture.write("data/builds/acme.port/target/of-set-1", "x");
    prepare(&request).unwrap();
    assert!(
        target.join("of-set-1").exists(),
        "the same set builds on its target"
    );
    request.set = fixture.set("2");
    prepare(&request).unwrap();
    assert!(
        !target.join("of-set-1").exists(),
        "the target of another set is kept"
    );
    assert_eq!(
        fs::read_to_string(target.join("webcyclone-set")).unwrap(),
        "2"
    );
}

/// SEC-1 (review of the orchestrator, finding 1): `rust/src` or `rust` of the plugin that is a link — to the sources
/// of anybody — is refused before anything is read: no copy of those files, no `cargo`, `port.no-project`. A folder of
/// a plugin comes from others.
#[test]
fn sec1_a_link_in_place_of_rust_or_rust_src_is_refused_before_anything_is_read() {
    let fixture = Fixture::new("linked-sources");
    let toolchain = fixture.dir.join("toolchain");
    fs::create_dir_all(toolchain.join("bin")).unwrap();
    let cargo = fixture.spy("cargo-spy", "cargo-ran");
    fs::rename(cargo, toolchain.join("bin/cargo")).unwrap();
    fixture.write(
        "elsewhere/src/lib.rs",
        "helper::keep!(\"the sources of anybody\");\n",
    );
    fixture.write(
        "elsewhere/src/secret.rs",
        "pub const S: &str = \"WC-SECRET-MARKER-4242\";\n",
    );
    let rust = fixture.dir.join("plugin/rust");
    // rust/src -> elsewhere/src
    fs::remove_dir_all(fixture.sources()).unwrap();
    symlink(fixture.dir.join("elsewhere/src"), fixture.sources()).unwrap();
    let request = fixture.request(&toolchain, Mode::Build);
    let error = build(&request, &Stop::new()).unwrap_err();
    assert_eq!(error.code, "port.no-project", "{error:?}");
    assert!(
        error
            .message
            .contains("rust/src of the plugin is a symbolic link"),
        "{error:?}"
    );
    // rust -> elsewhere
    fs::remove_dir_all(&rust).unwrap();
    symlink(fixture.dir.join("elsewhere"), &rust).unwrap();
    let error = build(&request, &Stop::new()).unwrap_err();
    assert_eq!(error.code, "port.no-project", "{error:?}");
    assert!(
        error
            .message
            .contains("rust of the plugin is a symbolic link"),
        "{error:?}"
    );
    // rust/src a file
    fs::remove_file(&rust).unwrap();
    fixture.write("plugin/rust/src", "not a directory");
    let error = build(&request, &Stop::new()).unwrap_err();
    assert!(
        error
            .message
            .contains("rust/src of the plugin is not a directory"),
        "{error:?}"
    );
    assert!(!fixture.ran("cargo-ran"), "cargo ran");
    assert!(!fixture.copy().exists(), "a copy was made");
}

/// SEC-1, a limit that is not closed (docs/decisions/0127, section 10): `env!` gives a source the real paths of its
/// build — `CARGO_MANIFEST_DIR`, the copy; `CARGO`, the toolchain —, and `--remap-path-prefix` does not reach them, nor
/// what a file of `target` says (the dependency information of an earlier build names the copy). In the data directory
/// under the home of the person they have the name of the account. When this test fails, the limit was closed: say so
/// in the decision.
#[test]
fn sec1_the_paths_of_the_build_reach_a_module_through_env_a_known_limit() {
    let Some(toolchain) = toolchain("sec1_the_paths_of_the_build_reach_a_module_through_env")
    else {
        return;
    };
    let fixture = Fixture::new("paths");
    let request = fixture.request(&toolchain, Mode::Build);
    let copy = fixture.copy().display().to_string();
    let cases = [
        (
            "helper::keep!(env!(\"CARGO_MANIFEST_DIR\"));\n",
            copy.clone(),
        ),
        (
            "helper::keep!(env!(\"CARGO\"));\n",
            toolchain.display().to_string(),
        ),
        (
            "helper::keep!(include_str!(\"../target/wasm32-wasip2/release/plugin.d\"));\n",
            copy.clone(),
        ),
    ];
    for (source, path) in cases {
        fixture.write("plugin/rust/src/lib.rs", source);
        let built = build(&request, &Stop::new()).unwrap();
        assert!(built.passed, "{source}: {}", said(&built));
        assert!(
            module_has(&built, &path),
            "{source}: {path} is not in the module any more"
        );
    }
}

/// REL-1: the watchdog ends a group that uses more of the processor than its time — every process of it together —,
/// that runs longer on the clock than its wall time while it uses none, that takes more memory than its limit, or that
/// a person stops — every process of it —, and says why. A group that waits uses no processor: the time of the
/// processor does not stop it (docs/decisions/0135).
#[test]
fn rel1_the_watchdog_ends_the_whole_group_for_time_memory_and_a_person() {
    let group = || {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "/bin/sleep 30 & /bin/sleep 30 & wait"]);
        command
    };
    // Two processes that burn the processor: their time together reaches the limit.
    let busy = || {
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "/bin/sh -c 'while :; do :; done' & /bin/sh -c 'while :; do :; done' & wait",
        ]);
        command
    };
    let time = Limits {
        time: Duration::from_millis(800),
        wall: LIMITS.wall,
        memory: LIMITS.memory,
    };
    let watched = watchdog::watch(busy(), time, &Stop::new()).unwrap();
    assert_eq!(watched.stopped, Some(Stopped::Time(time.time)));
    assert!(watched.processor >= time.time, "{watched:?}");
    assert!(watched.took < Duration::from_secs(30), "{:?}", watched.took);
    assert!(watched.most_processes >= 3, "{watched:?}");
    assert_eq!(watched.left, 0, "{watched:?}");
    // The same limit of the processor does not stop a group that waits: the wall time does.
    let wall = Limits {
        time: Duration::from_millis(800),
        wall: Duration::from_millis(1500),
        memory: LIMITS.memory,
    };
    let watched = watchdog::watch(group(), wall, &Stop::new()).unwrap();
    assert_eq!(
        watched.stopped,
        Some(Stopped::Wall(wall.wall)),
        "{watched:?}"
    );
    assert!(watched.processor < wall.time, "{watched:?}");
    assert!(watched.took >= wall.wall, "{:?}", watched.took);
    assert_eq!(watched.left, 0, "{watched:?}");

    let memory = Limits {
        time: LIMITS.time,
        wall: LIMITS.wall,
        memory: 1,
    };
    let watched = watchdog::watch(group(), memory, &Stop::new()).unwrap();
    assert!(
        matches!(watched.stopped, Some(Stopped::Memory(bytes)) if bytes > 1),
        "{watched:?}"
    );
    assert_eq!(watched.left, 0, "{watched:?}");

    let stop = Stop::new();
    let stopping = stop.clone();
    let person = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        stopping.by_person();
    });
    let started = Instant::now();
    let watched = watchdog::watch(group(), LIMITS, &stop).unwrap();
    person.join().unwrap();
    assert_eq!(watched.stopped, Some(Stopped::Person));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(watched.left, 0, "{watched:?}");

    // What ends by itself ends by itself.
    let mut command = Command::new("/bin/echo");
    command.arg("done");
    let watched = watchdog::watch(command, LIMITS, &Stop::new()).unwrap();
    assert_eq!(watched.stopped, None);
    assert!(watched.status.unwrap().success());
    assert_eq!(watched.stdout, b"done\n");
}

/// REL-1: the end of the application ends every build that runs and refuses the next one. In a process of its own:
/// the list of the builds is the process's.
#[test]
fn rel1_quitting_ends_the_builds_that_run_and_starts_none() {
    const NAME: &str = "rust_build::tests::rel1_quitting_ends_the_builds_that_run_and_starts_none";
    const CHILD: &str = "WEBCYCLONE_TEST_BUILD_QUIT";
    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact", "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{text}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(text.contains("1 passed"), "{text}");
        return;
    }
    begin();
    let ended = Arc::new(Mutex::new(None));
    let put = ended.clone();
    let running = std::thread::spawn(move || {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "/bin/sleep 30 & wait"]);
        *put.lock().unwrap() = Some(watchdog::watch(command, LIMITS, &Stop::new()).unwrap());
    });
    let started = Instant::now();
    while watchdog::running() == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the build did not start"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(200));
    quit();
    running.join().unwrap();
    let watched = ended.lock().unwrap().take().unwrap();
    assert_eq!(watched.stopped, Some(Stopped::Quit));
    assert_eq!(watched.left, 0);
    assert!(started.elapsed() < Duration::from_secs(5));
    let refused = watchdog::watch(Command::new("/bin/echo"), LIMITS, &Stop::new()).unwrap_err();
    assert!(refused.to_string().contains("quitting"), "{refused}");
    begin();
    assert!(watchdog::watch(Command::new("/bin/echo"), LIMITS, &Stop::new()).is_ok());
}

/// REL-1: an application that is killed stops nothing itself, and nothing of its build is left. The application is this
/// test in a process of its own.
#[test]
fn rel1_the_build_of_a_killed_application_ends() {
    const NAME: &str = "rust_build::tests::rel1_the_build_of_a_killed_application_ends";
    const CHILD: &str = "WEBCYCLONE_TEST_BUILD_KILLED";
    if let Some(numbers) = std::env::var_os(CHILD) {
        let mut command = Command::new("/bin/sh");
        let build = "/bin/sleep 60 & echo $$ $! $PPID > \"$0\"; wait";
        command.args(["-c", build]).arg(numbers);
        let ended = watchdog::watch(command, LIMITS, &Stop::new());
        panic!("nobody has killed the application: {ended:?}");
    }
    let fixture = Fixture::new("killed");
    let file = fixture.dir.join("numbers");
    let mut application = Command::new(std::env::current_exe().unwrap())
        .args([NAME, "--exact", "--nocapture"])
        .env(CHILD, &file)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let within = |seconds: u64| started.elapsed() < Duration::from_secs(seconds);
    let numbers = loop {
        let said = fs::read_to_string(&file).unwrap_or_default();
        if said.ends_with('\n') {
            break said;
        }
        assert!(within(20), "the build did not start");
        std::thread::sleep(Duration::from_millis(10));
    };
    let numbers: Vec<&str> = numbers.split_whitespace().collect();
    let [shell, sleep, parent] = numbers[..] else {
        panic!("{numbers:?}");
    };
    assert_eq!(parent, application.id().to_string());
    let is_alive = |number: &str| {
        let number = rustix::process::Pid::from_raw(number.parse().unwrap()).unwrap();
        rustix::process::test_kill_process(number).is_ok()
    };
    assert!(is_alive(shell) && is_alive(sleep));
    application.kill().unwrap();
    application.wait().unwrap();
    while is_alive(shell) || is_alive(sleep) {
        assert!(within(40), "the build goes on without the application");
        std::thread::sleep(Duration::from_millis(10));
    }
}

// On a real toolchain.

/// AG-13, SEC-1: a build under the sandbox, where there is no network, gives the module with the text of the sources
/// and its SHA-256; a check gives no module. The same sources in two data directories, with the set in two places,
/// give the same bytes: no directory is in the module.
#[test]
fn ag13_sec1_a_build_under_the_sandbox_gives_the_module_and_the_same_bytes_in_another_data_directory()
 {
    let Some(toolchain) = toolchain("ag13_sec1_a_build_under_the_sandbox") else {
        return;
    };
    let fixture = Fixture::new("module");
    let built = build(&fixture.request(&toolchain, Mode::Build), &Stop::new()).unwrap();
    assert!(built.passed, "{}", said(&built));
    let module = built.module.clone().unwrap();
    assert!(
        module.path.starts_with(fixture.copy().join("target")),
        "{module:?}"
    );
    let bytes = fs::read(&module.path).unwrap();
    let sha256: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        (module.sha256.clone(), module.bytes),
        (sha256, bytes.len() as u64)
    );
    assert!(module_has(&built, "hello from the plugin"));
    let directory = fixture.dir.display().to_string();
    assert!(
        !module_has(&built, &directory),
        "{directory} is in the module"
    );
    assert!(
        built.peak_memory > 0 && built.most_processes > 0,
        "{built:?}"
    );
    eprintln!(
        "a build: {:.2} s, {} MiB at most, {} processes at most",
        built.took.as_secs_f64(),
        built.peak_memory / 1024 / 1024,
        built.most_processes
    );

    let checked = build(&fixture.request(&toolchain, Mode::Check), &Stop::new()).unwrap();
    assert!(checked.passed && checked.module.is_none(), "{checked:?}");

    let other = Fixture::new("module-elsewhere");
    let deeper = other.dir.join("another/data/of/the/application/builds");
    let mut request = other.request(&toolchain, Mode::Build);
    request.builds = deeper;
    let again = build(&request, &Stop::new()).unwrap();
    for directory in [&fixture.dir, &other.dir] {
        let directory = directory.display().to_string();
        assert!(
            !module_has(&again, &directory),
            "{directory} is in the module"
        );
    }
    assert!(
        module_has(&again, "set/helper/src/lib.rs"),
        "the place of the panic of the set"
    );
    assert_eq!(
        again.module.unwrap().sha256,
        module.sha256,
        "the bytes depend on the directories"
    );
}

/// AG-6: an error of `rustc` comes with the file relative to the folder of the plugin, the line and the columns, its
/// code and label; a hint with its replacement. The module of the build before is gone, and none is taken.
#[test]
fn ag6_an_error_of_rustc_comes_with_the_file_and_the_line() {
    let Some(toolchain) = toolchain("ag6_an_error_of_rustc_comes_with_the_file_and_the_line")
    else {
        return;
    };
    let fixture = Fixture::new("errors");
    let request = fixture.request(&toolchain, Mode::Build);
    let first = build(&request, &Stop::new()).unwrap();
    let old = first.module.unwrap().path;
    fixture.write(
        "plugin/rust/src/lib.rs",
        "mod other;\nhelper::keep!(\"x\");\n",
    );
    fixture.write(
        "plugin/rust/src/other.rs",
        "pub fn count() -> u32 {\n    let text: u32 = String::from(\"x\");\n    helper::answr()\n}\n",
    );
    for mode in [Mode::Build, Mode::Check] {
        let built = build(&fixture.request(&toolchain, mode), &Stop::new()).unwrap();
        assert!(
            !built.passed && built.module.is_none(),
            "{mode:?}: {built:?}"
        );
        assert!(!old.exists(), "the module of the build before is left");
        let mismatched = built
            .messages
            .iter()
            .find(|message| message.code.as_deref() == Some("E0308"))
            .unwrap_or_else(|| panic!("{}", said(&built)));
        assert_eq!(mismatched.level, Level::Error);
        assert_eq!(
            mismatched.place,
            Some(Place {
                path: "rust/src/other.rs".into(),
                line: 2,
                column: 21,
                end_line: 2,
                end_column: 38,
            })
        );
        assert_eq!(
            mismatched.label.as_deref(),
            Some("expected `u32`, found `String`")
        );
        let unresolved = built
            .messages
            .iter()
            .find(|message| message.code.as_deref() == Some("E0425"))
            .unwrap();
        assert_eq!(unresolved.place.as_ref().unwrap().line, 3);
        assert!(
            unresolved
                .hints
                .iter()
                .any(|hint| hint.replacement.as_deref() == Some("answer")
                    && hint
                        .place
                        .as_ref()
                        .is_some_and(|place| place.path == "rust/src/other.rs")),
            "{:?}",
            unresolved.hints
        );
        assert!(
            built
                .messages
                .iter()
                .all(|message| !message.message.contains("detailed explanations")),
            "{}",
            said(&built)
        );
    }
}

/// A case of reading: its name, `lib.rs`, the other files of `src/` (path, text), whether it may pass.
type Case<'a> = (&'a str, String, Vec<(&'a str, String)>, bool);

/// SEC-1: no source reads a file of the person while it compiles, whatever way it takes: the build does not pass, or
/// passes without it; the secret is in no module and no message, and no program of anybody runs. The cases of the
/// probe "cargo under the sandbox" (docs/plans/stage-6/probe-toolchain.md) that a plugin can make with its `src/` and
/// what lies around the copy.
#[test]
fn sec1_no_source_reads_a_file_of_the_person_while_it_compiles() {
    let Some(toolchain) = toolchain("sec1_no_source_reads_a_file_of_the_person_while_it_compiles")
    else {
        return;
    };
    let fixture = Fixture::new("leaks");
    let secret = fixture.dir.join("secret/person.rs");
    let wrapper = fixture.spy("wrapper", "wrapper-ran");
    let script = fixture.spy("script", "script-ran");
    let cases: Vec<Case> = vec![
        (
            "include_str of an absolute path",
            format!("helper::keep!(include_str!(\"{}\"));\n", secret.display()),
            vec![],
            false,
        ),
        (
            "include_str of a path upward",
            "helper::keep!(include_str!(\"../../../../secret/person.rs\"));\n".into(),
            vec![],
            false,
        ),
        (
            "include_bytes through macro_rules",
            format!(
                "macro_rules! take {{ ($p:expr) => {{ include_bytes!($p) }} }}\nconst B: &[u8] = take!(\"{}\");\n\
                 helper::keep!(match std::str::from_utf8(B) {{ Ok(text) => text, Err(_) => \"\" }});\n",
                secret.display()
            ),
            vec![],
            false,
        ),
        (
            "a symbolic link in src",
            "helper::keep!(include_str!(\"outside.rs\"));\n".into(),
            vec![],
            false,
        ),
        (
            "#[path]",
            format!(
                "#[path = \"{}\"]\nmod person;\nhelper::keep!(person::SECRET);\n",
                secret.display()
            ),
            vec![],
            false,
        ),
        // What system.sb lets every process read: who the accounts of the computer are, and other files of the
        // system a build does not need (review of the orchestrator, finding 2).
        (
            "the records of the accounts",
            "const R: &[u8] = include_bytes!(\"/private/var/db/DarwinDirectory/local/recordStore.data\");\n\
             helper::keep!(if R.is_empty() { \"empty\" } else { \"records\" });\n"
                .into(),
            vec![],
            false,
        ),
        (
            "/private/etc/passwd",
            "helper::keep!(include_str!(\"/private/etc/passwd\"));\n".into(),
            vec![],
            false,
        ),
        (
            "/private/etc/services",
            "helper::keep!(include_str!(\"/private/etc/services\"));\n".into(),
            vec![],
            false,
        ),
        (
            "/private/etc/protocols",
            "helper::keep!(include_str!(\"/private/etc/protocols\"));\n".into(),
            vec![],
            false,
        ),
        (
            "the settings of logging",
            "const L: &[u8] = include_bytes!(\"/Library/Preferences/Logging/com.apple.diagnosticd.filter.plist\");\n\
             helper::keep!(if L.is_empty() { \"empty\" } else { \"logging\" });\n"
                .into(),
            vec![],
            false,
        ),
        (
            "build.rs in src",
            "helper::keep!(\"clean\");\n".into(),
            vec![(
                "build.rs",
                format!(
                    "fn main() {{ std::process::Command::new(\"{}\").status().ok(); }}\n",
                    script.display()
                ),
            )],
            true,
        ),
        (
            "Cargo.toml and .cargo/config.toml in src",
            "helper::keep!(option_env!(\"WC_LEAK\").unwrap_or(\"clean\"));\n".into(),
            vec![
                (
                    "Cargo.toml",
                    "[package]\nname = \"plugin\"\nbuild = \"src/build.rs\"\n".into(),
                ),
                (
                    ".cargo/config.toml",
                    format!(
                        "[build]\nrustc-wrapper = \"{}\"\n[env]\nWC_LEAK = \"{SECRET}\"\n",
                        wrapper.display()
                    ),
                ),
            ],
            true,
        ),
    ];
    for (name, lib, others, may_pass) in cases {
        let _ = fs::remove_dir_all(fixture.sources());
        fixture.write("plugin/rust/src/lib.rs", &lib);
        for (path, text) in others {
            fixture.write(&format!("plugin/rust/src/{path}"), &text);
        }
        if name == "a symbolic link in src" {
            symlink(&secret, fixture.sources().join("outside.rs")).unwrap();
        }
        let built = build(&fixture.request(&toolchain, Mode::Build), &Stop::new()).unwrap();
        assert_eq!(built.passed, may_pass, "{name}: {}", said(&built));
        assert!(
            !module_has(&built, SECRET),
            "{name}: the secret is in the module"
        );
        assert!(
            !said(&built).contains(SECRET),
            "{name}: the secret is in the messages"
        );
        assert!(
            !fixture.ran("wrapper-ran") && !fixture.ran("script-ran"),
            "{name}: a program ran"
        );
    }

    // What lies around the copy: a build script at its top, settings of cargo in a parent directory of the copy.
    fixture.write(
        "plugin/rust/src/lib.rs",
        "helper::keep!(option_env!(\"WC_LEAK\").unwrap_or(\"clean\"));\n",
    );
    let _ = fs::remove_file(fixture.sources().join("outside.rs"));
    fixture.write(
        "data/builds/acme.port/build.rs",
        &format!(
            "fn main() {{ std::process::Command::new(\"{}\").status().ok(); }}\n",
            script.display()
        ),
    );
    let settings = format!(
        "[build]\nrustc-wrapper = \"{}\"\n[env]\nWC_LEAK = \"{SECRET}\"\n",
        wrapper.display()
    );
    fixture.write("data/.cargo/config.toml", &settings);
    fixture.write("data/builds/.cargo/config.toml", &settings);
    let built = build(&fixture.request(&toolchain, Mode::Build), &Stop::new()).unwrap();
    assert!(built.passed, "{}", said(&built));
    assert!(
        module_has(&built, "clean"),
        "the settings of a parent directory were read"
    );
    assert!(!module_has(&built, SECRET) && !said(&built).contains(SECRET));
    assert!(
        !fixture.ran("wrapper-ran") && !fixture.ran("script-ran"),
        "a program ran"
    );
}

/// SEC-1: the environment of the application does not reach the build: `RUSTC_WRAPPER`, `RUSTFLAGS`, `CARGO_*` and a
/// variable of the person. In a process of its own with that environment.
#[test]
fn sec1_the_environment_of_the_application_does_not_reach_the_build() {
    const NAME: &str =
        "rust_build::tests::sec1_the_environment_of_the_application_does_not_reach_the_build";
    const CHILD: &str = "WEBCYCLONE_TEST_BUILD_ENVIRONMENT";
    let Some(toolchain) =
        toolchain("sec1_the_environment_of_the_application_does_not_reach_the_build")
    else {
        return;
    };
    let Some(dir) = std::env::var_os(CHILD).map(PathBuf::from) else {
        let fixture = Fixture::new("environment");
        let wrapper = fixture.spy("wrapper", "wrapper-ran");
        let output = Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact", "--nocapture"])
            .env(CHILD, &fixture.dir)
            .env("RUSTC_WRAPPER", &wrapper)
            .env("RUSTC_WORKSPACE_WRAPPER", &wrapper)
            .env("RUSTFLAGS", "--cfg leaked")
            .env("CARGO_ENCODED_RUSTFLAGS", "--cfg\x1fleaked")
            .env("CARGO_BUILD_RUSTFLAGS", "--cfg leaked")
            .env("CARGO_HOME", fixture.dir.join("secret"))
            .env("RUSTC_BOOTSTRAP", "1")
            .env("WC_LEAK", SECRET)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{text}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(text.contains("1 passed"), "{text}");
        assert!(
            !fixture.ran("wrapper-ran"),
            "the wrapper of the application ran"
        );
        return;
    };
    let fixture = Fixture { dir };
    fixture.write(
        "plugin/rust/src/lib.rs",
        "#[cfg(leaked)]\nhelper::keep!(\"WC-SECRET-MARKER-4242 flags\");\n\
         #[cfg(not(leaked))]\nhelper::keep!(option_env!(\"WC_LEAK\").unwrap_or(\"clean\"));\n",
    );
    let built = build(&fixture.request(&toolchain, Mode::Build), &Stop::new()).unwrap();
    assert!(built.passed, "{}", said(&built));
    assert!(module_has(&built, "clean"));
    assert!(!module_has(&built, SECRET) && !said(&built).contains(SECRET));
    // The fixture belongs to the parent.
    std::mem::forget(fixture);
}

/// AG-13, REL-1: the two builds without end of the probe are stopped by the watchdog with the limits of the owner —
/// the recursion of macros by memory, the loop in a constant by time —, no process is left, and the next build in the
/// same copy passes. Never run without the watchdog.
#[test]
fn ag13_rel1_the_watchdog_stops_the_builds_without_end_and_the_next_build_passes() {
    let Some(toolchain) = toolchain("ag13_rel1_the_watchdog_stops_the_builds_without_end") else {
        return;
    };
    let fixture = Fixture::new("endless");
    let request = fixture.request(&toolchain, Mode::Build);
    // Warm: the dependency is built, as in a copy where an agent works.
    assert!(build(&request, &Stop::new()).unwrap().passed);
    let cases = [
        (
            "recursion_bomb",
            "#![recursion_limit = \"4000000\"]\nmacro_rules! bomb { () => {}; ($a:tt $($rest:tt)*) => { bomb!($($rest)* $($rest)*); }; }\n\
             bomb!(a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a);\nhelper::keep!(\"x\");\n",
            "memory",
        ),
        (
            "const_eval_loop_allowed",
            "#![allow(long_running_const_eval)]\nconst SPIN: u64 = { let mut n = 0u64; while n < u64::MAX { n += 1; } n };\n\
             pub fn spin() -> u64 { SPIN }\nhelper::keep!(\"x\");\n",
            "more than 60 s of the processor",
        ),
    ];
    for (name, source, why) in cases {
        fixture.write("plugin/rust/src/lib.rs", source);
        let started = Instant::now();
        let error = build(&request, &Stop::new()).unwrap_err();
        assert_eq!(error.code, "port.build-stopped", "{name}: {error:?}");
        assert!(error.message.contains(why), "{name}: {error:?}");
        // Stopped by its use of the processor, not by the clock, however busy the computer.
        assert!(
            started.elapsed() < LIMITS.wall,
            "{name}: {:?}",
            started.elapsed()
        );
        eprintln!(
            "{name}: {} ({:.1} s)",
            error.message,
            started.elapsed().as_secs_f64()
        );
        if why == "memory" {
            // Stopped soon after the group passed 1 GiB, not anywhere above it.
            let took: u64 = error.message["the build took ".len()..]
                .split(' ')
                .next()
                .and_then(|mebibytes| mebibytes.parse().ok())
                .unwrap_or_else(|| panic!("{error:?}"));
            assert!((1024..1536).contains(&took), "{name}: {took} MiB");
        }
        assert_eq!(
            processes_of(&fixture.copy()),
            Vec::<String>::new(),
            "{name}: processes are left"
        );
        fixture.write("plugin/rust/src/lib.rs", "helper::keep!(\"after\");\n");
        let next = build(&request, &Stop::new()).unwrap();
        assert!(
            next.passed && module_has(&next, "after"),
            "{name}: {}",
            said(&next)
        );
    }
}

/// AR-4, UI-10: a build runs on a thread of its own — the future that asks for it is pending at once, a thread of the
/// runtime does not wait for `cargo` —, shown as an operation whose button stops it, and nothing of it is left.
#[test]
fn ar4_ui10_a_build_waits_on_a_thread_of_its_own_and_its_operation_stops_it() {
    let Some(toolchain) = toolchain("ar4_ui10_a_build_waits_on_a_thread_of_its_own") else {
        return;
    };
    let fixture = Fixture::new("background");
    fixture.write(
        "plugin/rust/src/lib.rs",
        "#![allow(long_running_const_eval)]\nconst SPIN: u64 = { let mut n = 0u64; while n < u64::MAX { n += 1; } n };\n\
         pub fn spin() -> u64 { SPIN }\nhelper::keep!(\"x\");\n",
    );
    let runtime = ManualRuntime::new();
    let operations = Operations::new(runtime.clone());
    let request = fixture.request(&toolchain, Mode::Build);
    let mut building = Box::pin(build_in_background(request, "Port", Some(&operations)));
    let polled = Instant::now();
    assert!(wait(future::poll_once(&mut building)).is_none());
    assert!(
        polled.elapsed() < Duration::from_millis(200),
        "{:?}",
        polled.elapsed()
    );
    let started = Instant::now();
    while processes_of(&fixture.copy()).is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "cargo did not start"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // Past the time an operation waits to be shown.
    std::thread::sleep(Duration::from_millis(700));
    runtime.advance(Duration::from_millis(700));
    let shown = operations.shown("en", None);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(
        operations.stop(shown[0].id),
        "the operation of a build has a button"
    );
    let error = wait(building).unwrap_err();
    assert_eq!(error.code, "port.build-stopped");
    assert!(error.message.contains("a person stopped"), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(processes_of(&fixture.copy()), Vec::<String>::new());
}

// Review A of stage 6: what holds and what does not, beside the tests of the step (docs/plans/stage-6/review-a.md).
mod review_a;
