//! What the checks need to know about the Cargo workspace.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

use serde_json::Value;

pub fn root() -> PathBuf {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = app.ancestors().nth(2).expect("crates/app is in the root");
    root.canonicalize().expect("the workspace root exists")
}

/// The output of `cargo metadata` with the resolved dependency graph of all platforms.
///
/// Cargo is asked once for all the tests of this binary: its answers are the same, and the calls
/// wait for one another on the lock of Cargo, which made a dozen of them take seconds.
pub fn metadata() -> Value {
    static METADATA: OnceLock<Value> = OnceLock::new();
    METADATA.get_or_init(ask_cargo).clone()
}

fn ask_cargo() -> Value {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--all-features"])
        .arg("--locked")
        .current_dir(root())
        .output()
        .expect("cargo metadata starts");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON")
}

/// The packages of `metadata` that are members of the workspace.
pub fn members(metadata: &Value) -> Vec<&Value> {
    let members = list(metadata, "workspace_members");
    list(metadata, "packages")
        .iter()
        .filter(|package| members.contains(&package["id"]))
        .collect()
}

/// `value[key]` as a string.
pub fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("no string `{key}` in {value}"))
}

/// `value[key]` as a list.
pub fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key]
        .as_array()
        .unwrap_or_else(|| panic!("no list `{key}` in {value}"))
}
