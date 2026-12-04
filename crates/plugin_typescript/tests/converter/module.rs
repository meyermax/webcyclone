//! The module itself: built from the sources of the repository, and given nothing but its five imports.

use std::{
    fs,
    path::{Path, PathBuf},
};

use futures_lite::future::block_on;
use sha2::{Digest, Sha256};
use webcyclone_plugin_typescript::Converter;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sha256(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The files under `directory`, relative to the root, without hidden ones.
fn files_under(directory: &str, found: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(root().join(directory))
        .expect("a folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| !name.starts_with('.'))
        .collect();
    entries.sort();
    for name in entries {
        let relative = format!("{directory}/{name}");
        if root().join(&relative).is_dir() {
            if relative != "crates/plugin_typescript/guest/target" {
                files_under(&relative, found);
            }
        } else {
            found.push(relative);
        }
    }
}

/// The lines `scripts/build-plugin-typescript.sh` writes into `module/inputs.txt` for the files as they are.
fn expected_inputs() -> String {
    let mut inputs = Vec::new();
    files_under("crates/plugin_typescript/guest", &mut inputs);
    inputs.push("rust-toolchain.toml".to_owned());
    inputs.push("scripts/build-plugin-typescript.sh".to_owned());
    inputs.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let module = "crates/plugin_typescript/module/typescript.wasm";
    inputs
        .iter()
        .chain([module.to_owned()].iter())
        .map(|input| format!("{}  {input}\n", sha256(&root().join(input))))
        .collect()
}

#[test]
fn pl1_the_module_is_built_from_the_sources_of_the_repository() {
    let written = fs::read_to_string(root().join("crates/plugin_typescript/module/inputs.txt"))
        .expect("inputs.txt");
    let written: String = written
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(
        written,
        expected_inputs(),
        "crates/plugin_typescript/module is not built from the sources as they are: run sh scripts/build-plugin-typescript.sh"
    );
}

#[test]
fn sec1_the_module_imports_nothing_but_stdio_its_environment_and_its_exit() {
    let engine = wasmtime::Engine::default();
    let bytes = fs::read(root().join("crates/plugin_typescript/module/typescript.wasm"))
        .expect("the module");
    let module = wasmtime::Module::new(&engine, bytes).expect("a module");
    let imports: Vec<String> = module
        .imports()
        .map(|import| format!("{}::{}", import.module(), import.name()))
        .collect();
    // No clock, no randomness, no files, no sockets: the host gives these five and the module asks no more.
    assert_eq!(
        imports,
        [
            "wasi_snapshot_preview1::environ_get",
            "wasi_snapshot_preview1::environ_sizes_get",
            "wasi_snapshot_preview1::fd_read",
            "wasi_snapshot_preview1::fd_write",
            "wasi_snapshot_preview1::proc_exit",
        ]
    );
}

#[test]
fn pl16_the_compiled_module_is_kept_in_the_cache_the_caller_names() {
    let cache = tempfile::tempdir().expect("a folder");
    let first = block_on(Converter::start(Some(cache.path().to_owned())));
    assert!(first.is_ok());
    let mut stored = 0;
    let mut folders = vec![cache.path().to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                stored += 1;
            }
        }
    }
    assert!(
        stored > 0,
        "nothing is in the cache {}",
        cache.path().display()
    );
    assert!(block_on(Converter::start(Some(cache.path().to_owned()))).is_ok());
}
