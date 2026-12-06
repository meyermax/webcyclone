//! Generates the recorder from the WIT files of the contract and `src/classes.txt` (AG-9, AG-10, AR-2).

#[allow(dead_code)]
#[path = "src/codegen.rs"]
mod codegen;

use std::{env, fs, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let wit = manifest.join("../../../crates/plugin_api/wit");
    let classes = manifest.join("src/classes.txt");
    for input in [&wit, &classes, &manifest.join("src/codegen.rs")] {
        println!("cargo:rerun-if-changed={}", input.display());
    }
    let text = fs::read_to_string(&classes).expect("src/classes.txt is readable");
    let source = codegen::generate(&wit, &text).unwrap_or_else(|problem| panic!("{problem}"));
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it")).join("recorder.rs");
    fs::write(out, source).expect("OUT_DIR is writable");
}
