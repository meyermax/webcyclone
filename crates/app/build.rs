//! Recompiles the crate when its string resources change (QA-4): `rust_i18n::i18n!` embeds them
//! at compile time, but the macro cannot tell Cargo which files it has read.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=locales");
}
