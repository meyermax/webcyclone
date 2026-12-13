//! The builder of the application on the closed set the host carries (step 4 of stage 6, docs/decisions/0127, 0129):
//! `set::lay_out` in a data directory of the test, `Set::build_set`, `rust_build::build` under the sandbox of the
//! system. The modules of `modules/` come out byte for byte, and what a source of a person could read or run while it
//! compiles stays closed with this set, not only with the small set of the tests of the core — a new set does not open
//! a way silently. On a real toolchain of Rust, which `WEBCYCLONE_TEST_RUST_TOOLCHAIN` names (its root, where
//! `bin/cargo` is); without it the tests say SKIPPED and pass.

use std::{
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
    path::{Path, PathBuf},
};

use webcyclone_core::rust_build::{BUILDS, BuildRequest, Built, Mode, Stop, build};
use webcyclone_plugin_host::set;

const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";
const SECRET: &str = "WC-SECRET-MARKER-4242";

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

/// A data directory of a test, a secret of the person outside of it, the folder of a plugin.
struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "webcyclone-host-build-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let fixture = Self {
            dir: dir.canonicalize().unwrap(),
        };
        fixture.write(
            "secret/person.rs",
            &format!("pub const SECRET: &str = \"{SECRET}\";\n"),
        );
        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }

    /// A build of `plugin` from `sources` with the set laid out as the application lays it out.
    fn request(&self, plugin: &str, sources: &Path, toolchain: &Path) -> BuildRequest {
        let set = set::lay_out(&self.data().join(set::SETS)).unwrap();
        BuildRequest::new(
            plugin,
            sources,
            set.build_set().unwrap(),
            toolchain,
            &self.data().join(BUILDS),
            Mode::Build,
        )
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

fn modules() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rust_guest/modules")
}

fn said(built: &Built) -> String {
    built
        .messages
        .iter()
        .map(|message| format!("{message:?}\n"))
        .collect()
}

fn module_has(built: &Built, text: &str) -> bool {
    built.module.as_ref().is_some_and(|module| {
        let bytes = fs::read(&module.path).unwrap();
        bytes
            .windows(text.len())
            .any(|window| window == text.as_bytes())
    })
}

/// AG-13, QA-3: the builder of the application, with the set of the host and under the sandbox, gives the modules of
/// the repository byte for byte — the ones `scripts/build-rust-modules.sh` built from the same sources without
/// another flag: what a person builds is what the repository has.
#[test]
fn ag13_qa3_the_builder_of_the_application_gives_the_modules_of_the_repository() {
    let Some(toolchain) =
        toolchain("ag13_qa3_the_builder_of_the_application_gives_the_modules_of_the_repository")
    else {
        return;
    };
    let fixture = Fixture::new("modules");
    for (module, folder) in [
        ("acme_todo", "acme-todo"),
        ("faults", "faults"),
        ("wasi_probe", "wasi-probe"),
        ("wasi_files", "wasi-files"),
        ("wasi_network", "wasi-network"),
    ] {
        let sources = modules().join(folder).join("src");
        let built = build(
            &fixture.request(&format!("acme.{folder}"), &sources, &toolchain),
            &Stop::new(),
        )
        .unwrap();
        assert!(built.passed, "{module}: {}", said(&built));
        let made = fs::read(&built.module.unwrap().path).unwrap();
        let kept = fs::read(modules().join(format!("{module}.wasm"))).unwrap();
        assert!(
            made == kept,
            "{module}: the builder of the application gives other bytes than the repository"
        );
    }
}

/// SEC-1: on the set of the host, too, a source reads no file of the person while it compiles — an absolute path, a
/// path upward, `#[path]`, a link in `src/` —, no program around the copy runs (settings of cargo in its parents, a
/// build script at its top, settings in `src/`), `rust/src` that is a link is refused before anything is read, and
/// the watchdog stops a build that eats the memory.
#[test]
fn sec1_on_the_set_of_the_host_no_source_reads_a_file_of_the_person_while_it_compiles() {
    let Some(toolchain) =
        toolchain("sec1_on_the_set_of_the_host_no_source_reads_a_file_of_the_person")
    else {
        return;
    };
    let fixture = Fixture::new("leaks");
    let secret = fixture.dir.join("secret/person.rs");
    let sources = fixture.dir.join("plugin/rust/src");
    let marker = fixture.dir.join("wrapper-ran");
    let wrapper = fixture.dir.join("spies/wrapper");
    fixture.write(
        "spies/wrapper",
        &format!(
            "#!/bin/sh\necho ran >> '{}'\nexec \"$@\"\n",
            marker.display()
        ),
    );
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let refused = [
        format!("pub const S: &str = include_str!(\"{}\");\n", secret.display()),
        "pub const S: &str = include_str!(\"../../../../secret/person.rs\");\n".to_owned(),
        format!("#[path = \"{}\"]\npub mod person;\n", secret.display()),
        "pub const S: &str = include_str!(\"outside.rs\");\n".to_owned(),
        "pub const S: &[u8] = include_bytes!(\"/private/var/db/DarwinDirectory/local/recordStore.data\");\n".to_owned(),
        "pub const S: &str = include_str!(\"/private/etc/passwd\");\n".to_owned(),
    ];
    for source in &refused {
        let _ = fs::remove_dir_all(&sources);
        fixture.write("plugin/rust/src/lib.rs", source);
        symlink(&secret, sources.join("outside.rs")).unwrap();
        let built = build(
            &fixture.request("acme.leaks", &sources, &toolchain),
            &Stop::new(),
        )
        .unwrap();
        assert!(!built.passed, "{source}: {}", said(&built));
        assert!(
            !said(&built).contains(SECRET),
            "{source}: the secret is in the messages"
        );
    }

    // Settings of cargo in the parents of the copy and in `src/`, a build script at the top of the copy and in `src/`.
    let _ = fs::remove_dir_all(&sources);
    fixture.write("plugin/rust/src/lib.rs", "pub fn answer() -> u32 { 42 }\n");
    let settings = format!(
        "[build]\nrustc-wrapper = \"{}\"\n[env]\nWC_LEAK = \"{SECRET}\"\n",
        wrapper.display()
    );
    fixture.write("plugin/rust/src/.cargo/config.toml", &settings);
    fixture.write(
        "plugin/rust/src/build.rs",
        &format!(
            "fn main() {{ std::fs::write(\"{}\", \"x\").ok(); }}\n",
            marker.display()
        ),
    );
    fixture.write("data/.cargo/config.toml", &settings);
    fixture.write("data/builds/.cargo/config.toml", &settings);
    fixture.write(
        "data/builds/acme.leaks/build.rs",
        &format!(
            "fn main() {{ std::fs::write(\"{}\", \"x\").ok(); }}\n",
            marker.display()
        ),
    );
    let built = build(
        &fixture.request("acme.leaks", &sources, &toolchain),
        &Stop::new(),
    )
    .unwrap();
    assert!(built.passed, "{}", said(&built));
    assert!(!module_has(&built, SECRET), "the secret is in the module");
    assert!(!fixture.ran("wrapper-ran"), "a program around the copy ran");

    // `rust/src` that is a link to the sources of anybody.
    fs::remove_dir_all(&sources).unwrap();
    fixture.write("elsewhere/src/lib.rs", "pub fn answer() -> u32 { 42 }\n");
    symlink(fixture.dir.join("elsewhere/src"), &sources).unwrap();
    let error = build(
        &fixture.request("acme.leaks", &sources, &toolchain),
        &Stop::new(),
    )
    .unwrap_err();
    assert_eq!(error.code, "port.no-project", "{error:?}");

    // A recursion of macros: stopped by the memory, nothing left, the next build passes.
    fs::remove_file(&sources).unwrap();
    fixture.write(
        "plugin/rust/src/lib.rs",
        "#![recursion_limit = \"4000000\"]\nmacro_rules! bomb { () => {}; ($a:tt $($rest:tt)*) => { bomb!($($rest)* $($rest)*); }; }\n\
         bomb!(a a a a a a a a a a a a a a a a a a a a a a a a a a a a a a);\n",
    );
    let error = build(
        &fixture.request("acme.leaks", &sources, &toolchain),
        &Stop::new(),
    )
    .unwrap_err();
    assert_eq!(error.code, "port.build-stopped", "{error:?}");
    assert!(error.message.contains("memory"), "{error:?}");
    fixture.write("plugin/rust/src/lib.rs", "pub fn answer() -> u32 { 42 }\n");
    let built = build(
        &fixture.request("acme.leaks", &sources, &toolchain),
        &Stop::new(),
    )
    .unwrap();
    assert!(built.passed, "{}", said(&built));
}
