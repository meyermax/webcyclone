//! The modules of the tests are built from the sources of the repository (QA-3): `scripts/build-grammar-modules.sh`
//! wrote the fingerprints of their inputs; with wasi-sdk the script with `--check` builds them again and compares
//! the bytes (a step of `scripts/ci.sh`).

use std::{collections::BTreeSet, path::Path};

use sha2::{Digest, Sha256};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the root of the repository")
}

fn sha256(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The files of a folder, relative to the root, without what is hidden or built.
fn files_of(folder: &Path, into: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if name.starts_with('.') || name == "target" {
            continue;
        }
        if path.is_dir() {
            files_of(&path, into);
        } else {
            let relative = path.strip_prefix(root()).expect("in the repository");
            into.insert(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// PL-11, QA-3: every input of the modules of grammars of the tests and every module is as the fingerprints say;
/// a file of the guest that is not among them is an input that was not built.
#[test]
fn pl11_qa3_the_grammar_modules_are_built_from_their_sources() {
    let inputs = root().join("crates/plugin_host/tests/grammars/inputs.txt");
    let text = std::fs::read_to_string(&inputs).expect("inputs.txt");
    let mut listed = BTreeSet::new();
    let mut stale = Vec::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let Some((sha, file)) = line.split_once("  ") else {
            continue;
        };
        listed.insert(file.to_owned());
        if sha256(&root().join(file)) != sha {
            stale.push(file.to_owned());
        }
    }
    assert!(
        stale.is_empty(),
        "these files are not the ones the modules of grammars were built from: {stale:?}; run sh \
         scripts/build-grammar-modules.sh"
    );
    let mut expected = BTreeSet::new();
    files_of(&root().join("plugin-sdk/grammar"), &mut expected);
    for file in [
        "crates/plugin_host/tests/grammars/hostile.c",
        "plugin-sdk/build-grammar.sh",
        "scripts/build-grammar-modules.sh",
        "rust-toolchain.toml",
        "crates/plugin_host/tests/grammars/json.wasm",
        "crates/plugin_host/tests/grammars/css.wasm",
        "crates/plugin_host/tests/grammars/hostile.wasm",
    ] {
        expected.insert(file.to_owned());
    }
    assert_eq!(
        listed, expected,
        "inputs.txt does not list the inputs there are; run sh scripts/build-grammar-modules.sh"
    );
    for grammar in [
        "crates.io tree-sitter-json 0.24.8 ",
        "crates.io tree-sitter-css 0.23.2 ",
    ] {
        assert!(text.contains(grammar), "{grammar}");
    }
}
