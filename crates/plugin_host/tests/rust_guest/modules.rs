//! The modules of these tests are built from the sources of the repository and the closed set the host carries (QA-3,
//! docs/decisions/0126): `scripts/build-rust-modules.sh` wrote the fingerprints of their inputs; with the target
//! wasm32-wasip2 the script with `--check` builds them again and compares the bytes (a step of `scripts/ci.sh`).

use std::path::Path;

use sha2::{Digest, Sha256};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the root of the repository")
}

fn sha256(path: &str) -> String {
    let bytes = std::fs::read(root().join(path)).unwrap_or_else(|error| panic!("{path}: {error}"));
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The sources of the modules, relative to the root, in the order of the script (`LC_ALL=C sort`).
fn sources(folder: &Path, into: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let relative = path.strip_prefix(root()).expect("in the repository");
            into.push(relative.to_string_lossy().into_owned());
        }
    }
}

/// QA-3, AG-13: every input of the modules — their sources, the archive of the set, the toolchain, the script — and
/// every module is as the fingerprints say; a source that is not among them was not built.
#[test]
fn qa3_ag13_the_modules_are_built_from_their_sources_and_the_set() {
    let modules = "crates/plugin_host/tests/rust_guest/modules";
    let mut inputs = Vec::new();
    sources(&root().join(modules), &mut inputs);
    inputs.sort_by(|left, right| left.as_bytes().cmp(right.as_bytes()));
    inputs.extend(
        [
            "crates/plugin_host/set.tar.gz",
            "rust-toolchain.toml",
            "scripts/build-rust-modules.sh",
        ]
        .map(str::to_owned),
    );
    for name in [
        "acme_todo",
        "acme_todo_panics",
        "acme_todo_wrong",
        "faults",
        "wasi_probe",
        "wasi_files",
        "wasi_network",
    ] {
        inputs.push(format!("{modules}/{name}.wasm"));
    }
    let expected: String = inputs
        .iter()
        .map(|path| format!("{}  {path}\n", sha256(path)))
        .collect();
    let recorded = std::fs::read_to_string(root().join(modules).join("modules.inputs"))
        .expect("the fingerprints");
    let differences: Vec<String> = expected
        .lines()
        .zip(recorded.lines().chain(std::iter::repeat("")))
        .filter(|(expected, recorded)| expected != recorded)
        .map(|(expected, recorded)| format!("now:      {expected}\nrecorded: {recorded}"))
        .collect();
    assert!(
        differences.is_empty() && expected.lines().count() == recorded.lines().count(),
        "the modules are not built from the current sources and set: run sh scripts/build-rust-modules.sh\n{}",
        differences.join("\n")
    );
}
