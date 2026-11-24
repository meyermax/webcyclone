//! Recompiles the crate when its string resources change (QA-4, docs/decisions/0005).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=locales");
}
